#!/usr/bin/env python3
"""Small, real-loopback TCP correctness oracle for PR #158, session C.

Usage: network_semantics.py --binary PATH --output NEW_DIRECTORY

The RESP reader follows tools/redis_compat/wire.py's tagged, binary-safe
observations. Bulk payloads remain bytes internally; complete attempted sends
and actual received bytes are saved separately, without lossy text decoding.
This is not a benchmark. SIGKILL/reopen observes process-crash recovery through
the OS page cache, and does not establish power-loss durability.
"""
import argparse
from contextlib import contextmanager
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import select
import signal
import socket
import subprocess
import sys
import time
import traceback


MAX_FRAME = 64 * 1024 * 1024 + 64 * 1024
PREFIX_WAIT = 0.025


def now():
    return datetime.now(timezone.utc).isoformat()


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def describe(value):
    if isinstance(value, bytes):
        if len(value) <= 256:
            return {"hex": value.hex(), "bytes": len(value)}
        return {"bytes": len(value), "sha256": hashlib.sha256(value).hexdigest()}
    if isinstance(value, (list, tuple)):
        return [describe(item) for item in value]
    if isinstance(value, dict):
        return {str(key): describe(item) for key, item in value.items()}
    return value


def atom(value):
    return value if isinstance(value, bytes) else str(value).encode()


def frame(args, padded=False):
    render = (lambda n: f"{n:017d}".encode()) if padded else (lambda n: str(n).encode())
    out = bytearray(b"*" + render(len(args)) + b"\r\n")
    cuts = [1, len(out) - 1, len(out)]
    for value in args:
        value = atom(value)
        start = len(out)
        out.extend(b"$" + render(len(value)) + b"\r\n")
        cuts.extend([start + 1, len(out) - 1, len(out)])
        if len(value) > 1:
            cuts.append(len(out) + len(value) // 2)
        out.extend(value)
        out.extend(b"\r\n")
        cuts.append(len(out) - 1)
    return bytes(out), sorted({cut for cut in cuts if 0 < cut < len(out)})


def bulk(value):
    return ["$", value]


def nil(protocol):
    return ["_", ""] if protocol == 3 else ["$", None]


class FixtureError(AssertionError):
    """A required observation was not established; do not call this a product bug."""


class HarnessAbort(BaseException):
    """Stop the entire suite; per-case failure handling must not swallow this."""


class Report:
    def __init__(self, root, binary):
        self.root = root
        self.events = (root / "observations.jsonl").open("w")
        self.sequence = 0
        self.connection = 0
        self.current = None
        self.owned_servers = []
        self.data = {
            "session": "C", "started_at": now(), "complete": False,
            "binary": str(binary), "binary_sha256": digest(binary),
            "script_sha256": digest(__file__), "platform": platform.platform(),
            "python": sys.version, "argv": sys.argv,
            "scope": "Own loopback services only; correctness, not performance",
            "recovery_scope": "ACK then SIGKILL/reopen; OS-page-cache survival, not power loss",
            "reader_source": "tools/redis_compat/wire.py at PR158 3207c15d",
            "assertion_attribution": "Compare the identical parent oracle before attributing any failure",
            "cases": [],
        }

    def event(self, kind, **fields):
        self.sequence += 1
        record = {"sequence": self.sequence, "at": now(), "kind": kind,
                  "case": self.current, **describe(fields)}
        self.events.write(json.dumps(record, ensure_ascii=False) + "\n")
        self.events.flush()

    def save(self):
        counts = {status: sum(row["status"] == status for row in self.data["cases"])
                  for status in ("passed", "failed", "running")}
        self.data["counts"] = counts
        temporary = self.root / "report.json.tmp"
        temporary.write_text(json.dumps(self.data, indent=2, ensure_ascii=False) + "\n")
        temporary.replace(self.root / "report.json")

    @contextmanager
    def case(self, name):
        self.current = name
        row = {"name": name, "status": "running", "started_at": now(), "assertions": 0}
        self.data["cases"].append(row)
        self.save()
        self.event("case_start")
        try:
            yield row
        except BaseException as error:
            interrupted = not isinstance(error, Exception)
            row.update(status="failed", error_type=type(error).__name__, error=str(error),
                       traceback=traceback.format_exc(),
                       qualification="harness interrupted" if interrupted else
                       "fixture prerequisite" if isinstance(error, FixtureError)
                       else "observation mismatch; parent comparison required")
            self.event("case_failure", **{key: value for key, value in row.items() if key != "name"})
            if interrupted:
                raise
        else:
            row["status"] = "passed"
            self.event("case_pass", assertions=row["assertions"])
        finally:
            row["finished_at"] = now()
            self.save()
            self.current = None

    def equal(self, label, actual, expected):
        passed = actual == expected
        self.data["cases"][-1]["assertions"] += 1
        self.event("assert_equal", label=label, passed=passed, actual=actual, expected=expected)
        if not passed:
            raise AssertionError(f"{label}: actual={describe(actual)!r}; expected={describe(expected)!r}")


class Server:
    def __init__(self, binary, mode, root, report, phase="initial"):
        self.root, self.report, self.phase = root, report, phase
        self.command = [str(binary), "127.0.0.1:0", "2"]
        if mode != "memory":
            store = root / "store"
            store.mkdir(exist_ok=True)
            self.command += [str(store), mode]
        self.process = None
        self.stdout = self.stderr = None
        self.port = None
        self.report.owned_servers.append(self)

    def start(self):
        stdout_path = self.root / f"{self.phase}.stdout.log"
        self.stdout = stdout_path.open("wb")
        self.stderr = (self.root / f"{self.phase}.stderr.log").open("wb")
        self.report.event("server_start", command=self.command, cwd=str(self.root))
        self.process = subprocess.Popen(self.command, cwd=self.root,
                                        stdout=self.stdout, stderr=self.stderr)
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            output = stdout_path.read_bytes()
            if b"\n" in output:
                host, raw_port = output.split(b"\n", 1)[0].decode().strip().rsplit(":", 1)
                if host != "127.0.0.1" or not 0 < int(raw_port) < 65536:
                    raise ValueError(f"unexpected startup address: {host}:{raw_port}")
                self.port = int(raw_port)
                self.report.event("server_ready", pid=self.process.pid, port=self.port)
                return
            if self.process.poll() is not None:
                raise RuntimeError(f"server exited before ready: {self.process.returncode}")
            time.sleep(0.01)
        raise TimeoutError("server startup exceeded 30 seconds")

    def kill(self):
        if self.process is None:
            return None
        already_exited = self.process.poll() is not None
        if not already_exited:
            self.process.kill()
        result = self.process.wait(timeout=10)
        self.report.event("server_exit", phase=self.phase, returncode=result,
                          killed_by_harness=not already_exited)
        return result

    def close(self):
        if self.process is not None and self.process.poll() is None:
            self.kill()
        for stream in (self.stdout, self.stderr):
            if stream is not None:
                stream.close()


class Connection:
    def __init__(self, server, protocol, label, receive_buffer=None):
        self.server = server
        self.report, self.protocol = server.report, protocol
        self.report.connection += 1
        self.name = f"{self.report.connection:04d}-{label}"
        self.buffer = bytearray()
        self.consumed = 0
        self.sent_bytes = self.received_bytes = 0
        self.peer_eof = False
        self.tx = (server.root / f"{self.name}.attempted-tx.bin").open("wb")
        self.rx = (server.root / f"{self.name}.received-rx.bin").open("wb")
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.sock.settimeout(15)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        if receive_buffer is not None:
            self.sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, receive_buffer)
        try:
            self.sock.connect(("127.0.0.1", server.port))
            self.report.event("connect", connection=self.name, port=server.port,
                              receive_buffer=self.sock.getsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF))
            if protocol == 3:
                self.hello(3)
        except BaseException:
            self.close()
            raise

    def __enter__(self):
        return self

    def __exit__(self, error_type, *_):
        try:
            if (error_type is None and not self.peer_eof
                    and self.server.process.poll() is None):
                # Wait for the owner to close a drained connection before the
                # next fixture needs both maxclients permits. On failure, close
                # immediately instead of implicitly draining a large reply.
                self.report.equal("normal close has no trailing reply", bytes(self.buffer), b"")
                self.sock.shutdown(socket.SHUT_WR)
                self.report.event("half_close", connection=self.name, reason="drained normal close")
                self.report.equal("drained half-close reaches EOF", self.receive(), b"")
        finally:
            self.close()

    def close(self):
        self.sock.close()
        self.tx.close()
        self.rx.close()

    def send(self, data, label="request"):
        offset = self.sent_bytes
        self.tx.write(data)
        self.tx.flush()
        self.sent_bytes += len(data)
        self.report.event("send_attempt", connection=self.name, label=label,
                          offset=offset, payload=data)
        self.sock.sendall(data)
        self.report.event("send_complete", connection=self.name, offset=offset, bytes=len(data))

    def receive(self):
        data = self.sock.recv(64 * 1024)
        if data:
            self.rx.write(data)
            self.rx.flush()
            self.received_bytes += len(data)
            self.buffer.extend(data)
        else:
            self.peer_eof = True
        return data

    def take(self, size):
        while len(self.buffer) < size:
            if not self.receive():
                raise EOFError("truncated RESP payload")
        data = bytes(self.buffer[:size])
        del self.buffer[:size]
        self.consumed += size
        return data

    def line(self):
        while True:
            end = self.buffer.find(b"\r\n")
            if end >= 0:
                return self.take(end + 2)
            if len(self.buffer) > MAX_FRAME:
                raise ValueError("reply line exceeds service limit")
            if not self.receive():
                raise EOFError("truncated RESP line")

    def value(self, depth=0):
        if depth > 64:
            raise ValueError("reply nesting exceeds decoder limit")
        line = self.line()
        if len(line) < 3:
            raise ValueError("empty RESP reply")
        tag, data = chr(line[0]), line[1:-2]
        if tag in "$!=":
            length = int(data)
            if length == -1:
                return [tag, None]
            if not 0 <= length <= MAX_FRAME:
                raise ValueError("invalid reply bulk length")
            payload = self.take(length)
            if self.take(2) != b"\r\n":
                raise ValueError("bad reply bulk terminator")
            return [tag, payload]
        if tag in "*~>%|":
            count = int(data)
            if count == -1:
                return [tag, None]
            if not 0 <= count <= 1 << 20:
                raise ValueError("invalid reply aggregate length")
            if tag in "%|":
                return [tag, [[self.value(depth + 1), self.value(depth + 1)] for _ in range(count)]]
            return [tag, [self.value(depth + 1) for _ in range(count)]]
        if tag not in "+-:,(_#":
            raise ValueError(f"unexpected RESP marker {tag!r}")
        return [tag, data.decode("utf8", errors="backslashreplace")]

    def read(self):
        start = self.consumed
        reply = self.value()
        self.report.event("reply", connection=self.name, offset=start,
                          bytes=self.consumed - start, response=reply)
        return reply

    def request(self, *args):
        self.send(frame(args)[0])
        return self.read()

    def hello(self, protocol):
        reply = self.request("HELLO", protocol)
        expected_tag = "%" if protocol == 3 else "*"
        self.report.equal("HELLO aggregate type", reply[0], expected_tag)
        if protocol == 3:
            pairs = reply[1]
        else:
            self.report.equal("HELLO array is key/value pairs", len(reply[1]) % 2, 0)
            pairs = list(zip(reply[1][::2], reply[1][1::2]))
        versions = [value for key, value in pairs if key == bulk(b"proto")]
        self.report.equal("HELLO negotiated proto (dynamic id retained, not compared)",
                          versions, [[":", str(protocol)]])
        self.protocol = protocol

    def quiet(self, label):
        start = time.monotonic()
        ready = bool(self.buffer) or bool(select.select([self.sock], [], [], PREFIX_WAIT)[0])
        if ready and not self.buffer:
            self.receive()
        self.report.equal(label + ": no early reply or EOF", ready, False)
        self.report.event("prefix_wait", connection=self.name, seconds=time.monotonic() - start)

    def eof(self):
        self.report.equal("no unconsumed reply after terminal error", bytes(self.buffer), b"")
        self.report.equal("protocol error closes only this connection", self.receive(), b"")


def ordinary(server, protocol):
    check = server.report.equal
    key, first, second = b"binary\0\xff\r\nkey", b"old\0\xff\r\nvalue", b"new\r\n\0\xff"
    deadline = int(time.time() * 1000) + 3_600_000
    with Connection(server, protocol, "ordinary") as client:
        client.hello(protocol)
        check("PING", client.request("PING"), ["+", "PONG"])
        check("binary SET NX with absolute TTL", client.request("SET", key, first, "NX", "PXAT", deadline), ["+", "OK"])
        check("binary GET", client.request("GET", key), bulk(first))
        check("failed NX keeps old value", client.request("SET", key, b"discard", "NX"), nil(protocol))
        check("XX GET returns old bytes", client.request("SET", key, second, "XX", "GET", "KEEPTTL"), bulk(first))
        check("conditional KEEPTTL retains exact deadline", client.request("PEXPIRETIME", key), [":", str(deadline)])
        check("XX missing does not create", client.request("SET", b"xx-missing", b"x", "XX"), nil(protocol))
        check("MGET preserves duplicates and protocol null", client.request("MGET", key, b"xx-missing", key),
              ["*", [bulk(second), nil(protocol), bulk(second)]])


def pipeline(server, protocol):
    with Connection(server, protocol, "pipeline128") as client:
        server.report.equal("counter seed", client.request("SET", b"pipeline-counter", 0), ["+", "OK"])
        commands, expected = [], []
        for index in range(32):
            value = f"value-{index}".encode()
            commands += [("SET", "pipeline-value", value), ("GET", "pipeline-value"),
                         ("MGET", "pipeline-value", "pipeline-missing", "pipeline-value"),
                         ("INCR", "pipeline-counter")]
            expected += [["+", "OK"], bulk(value), ["*", [bulk(value), nil(protocol), bulk(value)]],
                         [":", str(index + 1)]]
        client.send(b"".join(frame(command)[0] for command in commands), "128-command pipeline")
        for index, wanted in enumerate(expected):
            server.report.equal(f"pipeline reply {index + 1}/128", client.read(), wanted)
        server.report.equal("pipeline terminal state", client.request("GET", "pipeline-counter"), bulk(b"32"))


def fragmented(server, protocol):
    with Connection(server, protocol, "fragmented17") as client:
        key, value = b"fragment\0\xff", b"v\0\xff\r\nend"
        wire, cuts = frame(("SET", key, value), padded=True)
        previous = 0
        for cut in cuts:
            client.send(wire[previous:cut], f"fragment through byte {cut}")
            client.quiet(f"incomplete 17-digit-header command at byte {cut}")
            previous = cut
        client.send(wire[previous:], "final fragment")
        server.report.equal("fragmented SET completes once", client.read(), ["+", "OK"])
        server.report.equal("fragmented binary value", client.request("GET", key), bulk(value))


def database_state(server, protocol):
    check = server.report.equal
    with Connection(server, protocol, "database-state") as client:
        check("SELECT database 7", client.request("SELECT", 7), ["+", "OK"])
        check("write database 7", client.request("SET", "selected-key", "seven"), ["+", "OK"])
        check("SELECT database 0", client.request("SELECT", 0), ["+", "OK"])
        check("selected key absent in database 0", client.request("GET", "selected-key"), nil(protocol))
        check("return to database 7", client.request("SELECT", 7), ["+", "OK"])
        check("selected database retained", client.request("GET", "selected-key"), bulk(b"seven"))
    with Connection(server, protocol, "independent-db0") as client:
        check("new connection starts in database 0", client.request("GET", "selected-key"), nil(protocol))


def protocol_error(server, protocol, label, pieces, reason, half_close=False):
    with Connection(server, protocol, label) as client:
        for index, piece in enumerate(pieces):
            client.send(piece, f"invalid request fragment {index + 1}")
            if index + 1 < len(pieces) or half_close:
                client.quiet("incomplete erroneous request")
        if half_close:
            client.sock.shutdown(socket.SHUT_WR)
            client.report.event("half_close", connection=client.name)
        server.report.equal("protocol error text and precedence", client.read(),
                            ["-", "ERR Protocol error: " + reason])
        client.eof()


def ordered_error(server, protocol):
    reason = "invalid frame length" if protocol == 2 else "invalid length"
    with Connection(server, protocol, "valid-before-error") as client:
        client.send(frame(("SET", "before-error", "committed"))[0]
                    + b"*1\r\n$xx\r\n" + frame(("SET", "after-error", "never"))[0],
                    "valid command, malformed frame, forbidden suffix")
        server.report.equal("valid prefix reply survives", client.read(), ["+", "OK"])
        server.report.equal("error follows prefix reply", client.read(), ["-", "ERR Protocol error: " + reason])
        client.eof()
    with Connection(server, protocol, "error-observer") as observer:
        server.report.equal("only valid prefix was executed",
                            observer.request("MGET", "before-error", "after-error"),
                            ["*", [bulk(b"committed"), nil(protocol)]])


def extended_resp3(server):
    # Exact known input shape from tests/protocol/mod.rs, plus a fixed attributed array.
    annotated = (b"|1\r\n+note\r\n~1\r\n#t\r\n*?\r\n$3\r\nSET\r\n$1\r\nk\r\n"
                 b"|0\r\n$?\r\n;2\r\n\xff\0\r\n;1\r\nX\r\n;0\r\n.\r\n")
    with Connection(server, 3, "extended-resp3") as client:
        cut = len(annotated) - 3
        client.send(annotated[:cut], "attributes/streamed array/chunked binary prefix")
        client.quiet("streamed request waits for aggregate terminator")
        client.send(annotated[cut:] + frame(("GET", "k"))[0], "stream end and following command")
        server.report.equal("extended SET", client.read(), ["+", "OK"])
        server.report.equal("chunked binary data remains exact", client.read(), bulk(b"\xff\0X"))
        client.send(b"|0\r\n" + frame(("ECHO", b"attribute\0payload"))[0], "attributed ordinary array")
        server.report.equal("attributed ECHO", client.read(), bulk(b"attribute\0payload"))
        client.hello(2)
        server.report.equal("HELLO 2 changes null representation", client.request("GET", "extended-missing"), nil(2))
        client.hello(3)
        server.report.equal("HELLO 3 restores null representation", client.request("GET", "extended-missing"), nil(3))


def large_array_rows():
    rows = []
    for index in range(6):
        size = 768 * 1024 + index * 37
        block = b"array-item-" + str(index).encode() + b"\0\xff\r\n" + bytes(range(256))
        value = (block * ((size + len(block) - 1) // len(block)))[:size]
        rows.append((f"large-array-key-{index}".encode(), value))
    rows += [(b"large-array-empty", b""), (b"large-array-small", b"small\0\xff\r\nvalue")]
    return rows


def seed_large_array(server, protocol, rows):
    with Connection(server, protocol, "array-seed") as client:
        for index, (key, value) in enumerate(rows):
            server.report.equal(f"large array seed {index}", client.request("SET", key, value), ["+", "OK"])


def array_backpressure(server, protocol, rows, count):
    check = server.report.equal
    positions = {8: (0, None, 1, 6, 2, 3, 4, 5),
                 9: (5, None, 0, 7, 1, 6, 2, 3, 4)}[count]
    missing = f"large-array-missing-{count}".encode()
    marker_key = f"after-large-array-{count}".encode()
    keys = [missing if index is None else rows[index][0] for index in positions]
    expected = ["*", [nil(protocol) if index is None else bulk(rows[index][1])
                      for index in positions]]
    payload_bytes = sum(len(rows[index][1]) for index in positions if index is not None)
    with Connection(server, protocol, f"array-{count}-observer") as observer:
        check("backpressure marker starts absent", observer.request("GET", marker_key), nil(protocol))
        with Connection(server, protocol, f"array-{count}-slow-reader", receive_buffer=64 * 1024) as client:
            # Parent sockets keep the default send buffer. The fixed unread
            # receive window plus the Linux send autotuning ceiling must not
            # hold this entire reply; retain one extra I/O quantum as headroom.
            try:
                send_ceiling = int(Path("/proc/sys/net/ipv4/tcp_wmem").read_text().split()[2])
            except (OSError, ValueError, IndexError) as error:
                raise FixtureError("cannot establish Linux TCP buffer prerequisite") from error
            receive_capacity = client.sock.getsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF)
            capacity_guard = send_ceiling + receive_capacity + 64 * 1024
            client.report.event("backpressure_capacity", connection=client.name,
                                send_autotuning_ceiling=send_ceiling,
                                fixed_receive_capacity=receive_capacity,
                                capacity_guard_bytes=capacity_guard, expected_payload_bytes=payload_bytes)
            if payload_bytes <= capacity_guard:
                raise FixtureError("large reply does not exceed conservative TCP buffer capacity")
            client.send(frame(("MGET", *keys))[0], f"{count}-item large MGET only")
            if not select.select([client.sock], [], [], 5)[0]:
                raise FixtureError("large MGET did not begin a reply within 5 seconds")
            prefix = client.sock.recv(4, socket.MSG_PEEK)
            check("large array began before queuing following commands", prefix[:1], b"*")
            client.report.event("backpressure_prefix_observed", connection=client.name,
                                prefix=prefix, items=count,
                                expected_payload_bytes=payload_bytes)
            client.send(b"".join(frame(command)[0] for command in
                                 [("SET", marker_key, "done"),
                                  ("GET", marker_key), ("PING",)]),
                        "commands queued behind unread large reply")
            # A live side connection supplies the observation; elapsed time alone
            # is not treated as proof that the blocked command was processed.
            for index in range(3):
                check(f"other connection remains live {index}", observer.request("PING"), ["+", "PONG"])
                marker = observer.request("GET", marker_key)
                client.report.event("backpressure_marker", observation=index, response=marker)
                if marker != nil(protocol):
                    raise FixtureError("output backpressure prerequisite not established: suffix already executed")
                time.sleep(0.025)
            client.sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 1024 * 1024)
            client.report.event("backpressure_drain", connection=client.name,
                                receive_capacity=client.sock.getsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF))
            check(f"{count}-item directory preserves distinct payloads, nil, empty and order", client.read(), expected)
            check("queued SET reply after array", client.read(), ["+", "OK"])
            check("queued GET reply after SET", client.read(), bulk(b"done"))
            check("queued PING reply is last", client.read(), ["+", "PONG"])
            check("suffix becomes visible after drain", observer.request("GET", marker_key), bulk(b"done"))


def run_cell(binary, output, report, mode, protocol):
    name = f"{mode}-resp{protocol}"
    root = output / name
    root.mkdir()
    server = Server(binary, mode, root, report)
    try:
        with report.case(name + "/startup") as startup:
            server.start()
        if startup["status"] != "passed":
            return
        array_rows = large_array_rows()
        cases = [("binary-conditionals-ttl", lambda: ordinary(server, protocol)),
                 ("pipeline-128", lambda: pipeline(server, protocol)),
                 ("17-digit-header-fragments", lambda: fragmented(server, protocol)),
                 ("connection-database-state", lambda: database_state(server, protocol))]
        length_error = "invalid frame length" if protocol == 2 else "invalid length"
        term_error = "bad header terminator" if protocol == 2 else "expected CRLF"
        cases += [
            ("complete-invalid-length", lambda: protocol_error(server, protocol, "complete-invalid", [b"*1\r\n$xx\r\n"], length_error)),
            ("fragmented-invalid-length", lambda: protocol_error(server, protocol, "fragmented-invalid", [b"*1\r\n$xx", b"\r", b"\n"], length_error)),
            ("bad-terminator-precedes-invalid-digit", lambda: protocol_error(server, protocol, "bad-terminator", [b"*1\r\n$xx", b"\r", b"X"], term_error)),
            ("incomplete-at-eof", lambda: protocol_error(server, protocol, "truncated", [b"*1\r\n$4\r\nPIN"], "truncated request", half_close=True)),
            ("17-digit-count-limit", lambda: protocol_error(server, protocol, "count-limit17", [b"*99999999999999999\r\n"],
                 "invalid or oversized multibulk count" if protocol == 2 else "RESP frame exceeds limit")),
            ("18-digit-header-limit", lambda: protocol_error(server, protocol, "count-limit18", [b"*999999999999999999\r\n"],
                 "invalid frame length" if protocol == 2 else "RESP frame exceeds limit")),
            ("valid-prefix-error-suffix", lambda: ordered_error(server, protocol)),
            ("large-mget-seed", lambda: seed_large_array(server, protocol, array_rows)),
            ("large-mget-eight-backpressure", lambda: array_backpressure(server, protocol, array_rows, 8)),
            ("large-mget-nine-backpressure", lambda: array_backpressure(server, protocol, array_rows, 9)),
        ]
        if protocol == 3:
            cases.append(("attributes-streaming-negotiation", lambda: extended_resp3(server)))
        arrays_seeded = False
        for case_name, run in cases:
            with report.case(name + "/" + case_name):
                if case_name in ("large-mget-eight-backpressure", "large-mget-nine-backpressure") and not arrays_seeded:
                    raise FixtureError("large-array seed prerequisite failed")
                run()
                if case_name == "large-mget-seed":
                    arrays_seeded = True
        if mode == "memory":
            report.event("recovery_not_applicable", mode=mode, protocol=protocol)
            return
        deadline = int(time.time() * 1000) + 3_600_000
        recovered = b"acknowledged\0\xff\r\nvalue"
        with report.case(name + "/ack-then-sigkill") as acknowledged:
            with Connection(server, protocol, "ack-before-kill") as client:
                report.equal("recovery SELECT 7", client.request("SELECT", 7), ["+", "OK"])
                report.equal("plain mutation ACK", client.request("SET", "ack-plain", recovered), ["+", "OK"])
                report.equal("TTL mutation ACK", client.request("SET", "ack-expiring", recovered, "PXAT", deadline), ["+", "OK"])
                report.event("last_ack_observed_before_sigkill", mode=mode, protocol=protocol, deadline_ms=deadline)
                report.equal("owned process killed without service shutdown", server.kill(), -signal.SIGKILL)
        if acknowledged["status"] == "passed":
            reopened = Server(binary, mode, root, report, phase="reopen")
            try:
                with report.case(name + "/ack-reopen"):
                    reopened.start()
                    with Connection(reopened, protocol, "after-reopen") as client:
                        report.equal("reopen SELECT 7", client.request("SELECT", 7), ["+", "OK"])
                        report.equal("both acknowledged binary values recover", client.request("MGET", "ack-plain", "ack-expiring"),
                                     ["*", [bulk(recovered), bulk(recovered)]])
                        report.equal("absolute TTL survives restart exactly", client.request("PEXPIRETIME", "ack-expiring"), [":", str(deadline)])
            finally:
                reopened.close()
    finally:
        server.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--timeout-seconds", type=float, default=180,
                        help="whole-suite wall-time budget; expiry aborts and closes owned servers")
    args = parser.parse_args()
    binary, output = args.binary.resolve(), args.output.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error("--binary must identify an existing executable")
    if not math.isfinite(args.timeout_seconds) or args.timeout_seconds <= 0:
        parser.error("--timeout-seconds must be finite and positive")
    if output.exists() and any(output.iterdir()):
        parser.error("--output must be new or empty; existing evidence will not be overwritten")
    output.mkdir(parents=True, exist_ok=True)
    report = Report(output, binary)
    report.data["timeout_seconds"] = args.timeout_seconds

    def abort(signum, _frame):
        reason = ("whole-suite wall-time budget expired" if signum == signal.SIGALRM
                  else f"received {signal.Signals(signum).name}")
        raise HarnessAbort(reason)

    handlers = {number: signal.signal(number, abort)
                for number in (signal.SIGALRM, signal.SIGTERM, signal.SIGINT)}
    signal.setitimer(signal.ITIMER_REAL, args.timeout_seconds)
    try:
        for mode in ("memory", "write", "sync"):
            for protocol in (2, 3):
                run_cell(binary, output, report, mode, protocol)
        report.data["complete"] = True
    except HarnessAbort as error:
        report.data["aborted"] = {"at": now(), "reason": str(error)}
        report.event("suite_aborted", reason=str(error))
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        # Also covers interruption during a cell's own cleanup. Closing a
        # previously stopped server is idempotent and emits no duplicate exit.
        for server in report.owned_servers:
            try:
                server.close()
            except Exception as error:
                record = {"phase": server.phase, "error": repr(error)}
                report.data.setdefault("cleanup_errors", []).append(record)
                report.event("cleanup_failure", **record)
        report.data["finished_at"] = now()
        report.save()
        report.events.close()
        for number, handler in handlers.items():
            signal.signal(number, handler)
    print(json.dumps({"report": str(output / "report.json"), **report.data["counts"]}))
    return 1 if (report.data["counts"]["failed"] or not report.data["complete"]
                 or report.data.get("cleanup_errors")) else 0


if __name__ == "__main__":
    raise SystemExit(main())
