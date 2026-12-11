#!/usr/bin/env python3
"""Normal loopback MGET framing sequences, with exact retained wire evidence.

This is a correctness fixture, not a benchmark. It starts only its own server
processes on 127.0.0.1:0 and never targets an existing service. No malformed
requests, fault injection, persistence reopen or resource saturation is used.

Usage: framing_wire_cases.py --binary PATH --output NEW_DIRECTORY
       framing_wire_cases.py --plan-only
"""

from __future__ import annotations

import argparse
from contextlib import contextmanager
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import signal
import socket
import subprocess
import sys
import time
import traceback


MODES = ("memory", "write", "sync")
PROTOCOLS = (2, 3)
WIDTHS = (340, 341, 342, 511, 512)
CASE_NAMES = (
    "setup", "dense_single", "dense_pipeline", "mixed_single",
    "mixed_pipeline", "restore_and_final",
)
EXPECTED_CASES = len(MODES) * len(PROTOCOLS) * len(CASE_NAMES)
EXPECTED_COMMANDS = 786
EXPECTED_EXCHANGES = 276
MAX_REPLY_BYTES = 2 * 1024 * 1024


def now():
    return datetime.now(timezone.utc).isoformat()


def digest(path):
    value = hashlib.sha256()
    with Path(path).open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            value.update(block)
    return value.hexdigest()


def plan():
    """Return the frozen normal-flow plan without I/O or process creation."""
    return {
        "schema": "session-c-framing-wire-v1",
        "scope": "normal loopback response correctness; no performance or reopen claim",
        "modes": list(MODES), "protocols": list(PROTOCOLS),
        "widths": list(WIDTHS), "distinct_keys": 64, "dense_value_bytes": 128,
        "cases": [f"{mode}-resp{protocol}/{name}" for mode in MODES
                  for protocol in PROTOCOLS for name in CASE_NAMES],
        "expected_cases": EXPECTED_CASES,
        "expected_commands": EXPECTED_COMMANDS,
        "expected_exchanges": EXPECTED_EXCHANGES,
        "mixed_shape": "same 64 keys: key 0 empty, key 1 absent, other 62 unchanged",
        "single_flow": "send/read MGET, then send/read PING, then send/read GET",
        "pipeline_flow": "send MGET+PING+GET together; compare the complete ordered reply",
        "durability_boundary": "ordinary Write/Sync commands only; no kill/reopen assertion",
        "direct_path_boundary": "Memory single MGET can reach direct arrays; pipeline/Write/Sync are controls",
    }


def command(*args):
    encoded = [arg if isinstance(arg, bytes) else str(arg).encode("ascii") for arg in args]
    return (b"*" + str(len(encoded)).encode("ascii") + b"\r\n" +
            b"".join(bulk(arg) for arg in encoded))


def bulk(value):
    return b"$" + str(len(value)).encode("ascii") + b"\r\n" + value + b"\r\n"


def array_reply(values, protocol):
    nil = b"_\r\n" if protocol == 3 else b"$-1\r\n"
    return (b"*" + str(len(values)).encode("ascii") + b"\r\n" +
            b"".join(nil if value is None else bulk(value) for value in values))


def rows():
    keys = [b"framing\x00\xff\r\n/" + bytes([index]) + b"/key" for index in range(64)]
    values = [bytes((index * 17 + offset * 31) % 256 for offset in range(128))
              for index in range(64)]
    return keys, values


class HarnessAbort(BaseException):
    pass


class Budget:
    def __init__(self, seconds):
        self.deadline = time.monotonic() + seconds
        self.interrupted = None

    def remaining(self, limit=5.0):
        if self.interrupted is not None:
            raise HarnessAbort(self.interrupted)
        remaining = self.deadline - time.monotonic()
        if remaining <= 0:
            raise HarnessAbort("whole-suite wall-time budget expired")
        return min(limit, remaining)


class Report:
    def __init__(self, root, binary, budget):
        self.root, self.budget = root, budget
        self.events = (root / "observations.jsonl").open("x", encoding="utf-8")
        self.current = None
        self.sequence = 0
        self.owners = []
        self.data = {
            "session": "C", "started_at": now(), "complete": False,
            "binary": str(binary), "binary_sha256": digest(binary),
            "script_sha256": digest(__file__), "platform": platform.platform(),
            "python": sys.version, "argv": sys.argv, "plan": plan(),
            "commands": 0, "exchanges": 0, "assertions": 0, "cases": [],
            "attribution": "a mismatch requires the identical parent oracle; not automatically a product regression",
        }

    def event(self, kind, **fields):
        self.sequence += 1
        row = {"sequence": self.sequence, "at": now(), "kind": kind,
               "case": self.current["name"] if self.current else None, **fields}
        self.events.write(json.dumps(row, ensure_ascii=False) + "\n")
        self.events.flush()

    def save(self):
        self.data["counts"] = {
            status: sum(row["status"] == status for row in self.data["cases"])
            for status in ("passed", "failed", "running")
        }
        self.data["counts"]["expected"] = EXPECTED_CASES
        temporary = self.root / "report.json.tmp"
        temporary.write_text(json.dumps(self.data, indent=2, ensure_ascii=False) + "\n")
        temporary.replace(self.root / "report.json")

    def check(self, label, passed, **details):
        self.budget.remaining()
        self.data["assertions"] += 1
        if self.current is not None:
            self.current["assertions"] += 1
        self.event("assertion", label=label, passed=bool(passed), **details)
        if not passed:
            raise AssertionError(label)

    @contextmanager
    def case(self, name):
        self.budget.remaining()
        row = {"name": name, "status": "running", "started_at": now(), "assertions": 0}
        self.data["cases"].append(row)
        self.current = row
        self.save()
        try:
            yield
        except BaseException as error:
            row.update(status="failed", error_type=type(error).__name__, error=str(error),
                       traceback=traceback.format_exc())
            raise
        else:
            row["status"] = "passed"
        finally:
            row["finished_at"] = now()
            self.event("case_end", status=row["status"])
            self.save()
            self.current = None


class Server:
    def __init__(self, binary, mode, root, report):
        self.root, self.report = root, report
        self.process = None
        self.stdout = self.stderr = None
        self.port = None
        self.command = [str(binary), "127.0.0.1:0", "2"]
        if mode != "memory":
            store = root / "store"
            store.mkdir()
            self.command += [str(store), mode]
        report.owners.append(self)

    def start(self):
        self.report.budget.remaining()
        output = self.root / "server.stdout.log"
        self.stdout = output.open("xb")
        self.stderr = (self.root / "server.stderr.log").open("xb")
        self.process = subprocess.Popen(self.command, cwd=self.root,
                                        stdout=self.stdout, stderr=self.stderr)
        self.report.event("server_start", command=self.command, pid=self.process.pid)
        startup_deadline = time.monotonic() + 30.0
        while True:
            delay = self.report.budget.remaining(0.01)
            first = output.read_bytes().split(b"\n", 1)
            if len(first) == 2:
                host, raw_port = first[0].decode("ascii").strip().rsplit(":", 1)
                port = int(raw_port)
                if host != "127.0.0.1" or not 0 < port < 65536:
                    raise ValueError("server did not declare an owned loopback endpoint")
                self.port = port
                self.report.event("server_ready", host=host, port=port)
                return
            if self.process.poll() is not None:
                raise RuntimeError(f"owned server exited during startup: {self.process.returncode}")
            if time.monotonic() >= startup_deadline:
                raise TimeoutError("owned server startup exceeded 30 seconds")
            time.sleep(delay)

    def close(self):
        if self.process is not None:
            forced = False
            if self.process.poll() is None:
                self.process.terminate()
                try:
                    self.process.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    forced = True
                    self.process.kill()
                    self.process.wait(timeout=3)
            self.report.event("owned_server_cleanup", pid=self.process.pid,
                              returncode=self.process.returncode, forced_cleanup=forced,
                              scope="teardown only; no persistence or fault-injection assertion")
            self.process = None
        for name in ("stdout", "stderr"):
            stream = getattr(self, name)
            if stream is not None:
                stream.close()
                setattr(self, name, None)


class Wire:
    def __init__(self, server, report):
        self.report = report
        self.sock = None
        self.tx = self.rx = self.expected = self.receipts = None
        try:
            self.tx = (server.root / "attempted-tx.bin").open("xb")
            self.rx = (server.root / "received-rx.bin").open("xb")
            self.expected = (server.root / "expected-fixed-replies.bin").open("xb")
            self.receipts = (server.root / "exchanges.jsonl").open("x", encoding="utf-8")
            self.sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            self.sock.settimeout(report.budget.remaining())
            self.sock.connect(("127.0.0.1", server.port))
        except BaseException:
            self.close()
            raise

    def close(self):
        if self.sock is not None:
            self.sock.close()
            self.sock = None
        for name in ("tx", "rx", "expected", "receipts"):
            stream = getattr(self, name)
            if stream is not None:
                stream.close()
                setattr(self, name, None)

    def send(self, data, command_count):
        self.sock.settimeout(self.report.budget.remaining())
        offset = self.tx.tell()
        self.tx.write(data)
        self.tx.flush()
        self.report.event("send_attempt", offset=offset, bytes=len(data), commands=command_count)
        self.sock.sendall(data)
        self.report.data["commands"] += command_count
        return offset

    def exact(self, length):
        if not 0 <= length <= MAX_REPLY_BYTES:
            raise ValueError("reply length exceeds the fixture's declared bound")
        parts = []
        remaining = length
        while remaining:
            self.sock.settimeout(self.report.budget.remaining())
            part = self.sock.recv(min(remaining, 64 * 1024))
            if not part:
                raise EOFError("owned server closed before the expected response ended")
            self.rx.write(part)
            self.rx.flush()
            parts.append(part)
            remaining -= len(part)
        return b"".join(parts)

    def line(self):
        line = bytearray()
        while not line.endswith(b"\r\n"):
            if len(line) >= 4096:
                raise ValueError("HELLO reply line exceeds fixture bound")
            line.extend(self.exact(1))
        return bytes(line)

    def hello_value(self, depth=0):
        if depth > 8:
            raise ValueError("HELLO nesting exceeds fixture bound")
        line = self.line()
        tag, data = line[:1], line[1:-2]
        if tag == b"$":
            length = int(data)
            if length == -1:
                return tag, None
            value = self.exact(length)
            if self.exact(2) != b"\r\n":
                raise ValueError("HELLO bulk terminator differs")
            return tag, value
        if tag in (b"*", b"%"):
            count = int(data)
            if not 0 <= count <= 128:
                raise ValueError("HELLO aggregate size exceeds fixture bound")
            return tag, [self.hello_value(depth + 1)
                         for _ in range(count * (2 if tag == b"%" else 1))]
        if tag == b":":
            return tag, int(data)
        if tag in (b"+", b"-", b"_", b"#", b","):
            return tag, data
        raise ValueError(f"unexpected HELLO marker: {tag!r}")

    def receipt(self, **data):
        self.report.data["exchanges"] += 1
        data = {"case": self.report.current["name"], **data}
        self.receipts.write(json.dumps(data) + "\n")
        self.receipts.flush()

    def hello(self, protocol):
        request = command("HELLO", protocol)
        tx_offset, rx_offset = self.send(request, 1), self.rx.tell()
        tag, values = self.hello_value()
        self.receipt(label="HELLO", tx_offset=tx_offset, tx_bytes=len(request),
                     rx_offset=rx_offset, rx_bytes=self.rx.tell() - rx_offset,
                     fixed_expected=False, reason="dynamic server id retained without normalization")
        self.report.check("HELLO aggregate type", tag == (b"%" if protocol == 3 else b"*"))
        self.report.check("HELLO contains one exact protocol field",
                          len(values) % 2 == 0 and
                          [value for key, value in zip(values[::2], values[1::2])
                           if key == (b"$", b"proto")] == [(b":", protocol)])

    def exchange(self, label, request, wanted, command_count=1):
        tx_offset, rx_offset = self.send(request, command_count), self.rx.tell()
        expected_offset = self.expected.tell()
        self.expected.write(wanted)
        self.expected.flush()
        actual = self.exact(len(wanted))
        same = actual == wanted
        self.receipt(label=label, tx_offset=tx_offset, tx_bytes=len(request),
                     rx_offset=rx_offset, rx_bytes=len(actual),
                     expected_offset=expected_offset, expected_bytes=len(wanted),
                     fixed_expected=True, equal=same,
                     actual_sha256=hashlib.sha256(actual).hexdigest(),
                     expected_sha256=hashlib.sha256(wanted).hexdigest())
        self.report.check(label, same, bytes=len(actual))

    def finish(self):
        self.exchange("QUIT returns OK after all replies", command("QUIT"), b"+OK\r\n")
        self.sock.settimeout(self.report.budget.remaining())
        remainder = self.sock.recv(1)
        if remainder:
            self.rx.write(remainder)
            self.rx.flush()
        self.report.check("normal QUIT has no trailing reply and reaches EOF", remainder == b"")


def array_flows(wire, keys, values, protocol, pipeline):
    for width in WIDTHS:
        operands = [keys[index % 64] for index in range(width)]
        wanted = array_reply([values[index % 64] for index in range(width)], protocol)
        mget = command("MGET", *operands)
        ping, get = command("PING"), command("GET", keys[63])
        suffix = b"+PONG\r\n" + bulk(values[63])
        label = f"width-{width}"
        if pipeline:
            wire.exchange(label + " MGET/PING/GET pipeline preserves all bytes and order",
                          mget + ping + get, wanted + suffix, 3)
        else:
            wire.exchange(label + " isolated MGET exact reply", mget, wanted)
            wire.exchange(label + " subsequent PING", ping, b"+PONG\r\n")
            wire.exchange(label + " subsequent GET preserves state", get, bulk(values[63]))


def run_cell(binary, output, report, mode, protocol):
    name = f"{mode}-resp{protocol}"
    root = output / name
    root.mkdir()
    server = Server(binary, mode, root, report)
    wire = None
    keys, values = rows()
    try:
        with report.case(name + "/setup"):
            server.start()
            wire = Wire(server, report)
            wire.hello(protocol)
            wire.exchange("64 distinct binary keys receive their distinct 128-byte values",
                          b"".join(command("SET", key, value) for key, value in zip(keys, values)),
                          b"+OK\r\n" * 64, 64)
        with report.case(name + "/dense_single"):
            array_flows(wire, keys, values, protocol, False)
        with report.case(name + "/dense_pipeline"):
            array_flows(wire, keys, values, protocol, True)
        mixed = list(values)
        mixed[0], mixed[1] = b"", None
        with report.case(name + "/mixed_single"):
            wire.exchange("same key set gains one empty and one missing value",
                          command("SET", keys[0], b"") + command("DEL", keys[1]),
                          b"+OK\r\n:1\r\n", 2)
            array_flows(wire, keys, mixed, protocol, False)
        with report.case(name + "/mixed_pipeline"):
            array_flows(wire, keys, mixed, protocol, True)
        with report.case(name + "/restore_and_final"):
            wire.exchange("restore original values after mixed arrays",
                          command("SET", keys[0], values[0]) + command("SET", keys[1], values[1]),
                          b"+OK\r\n" * 2, 2)
            wire.exchange("final 64-key state equals the seeded state",
                          command("MGET", *keys), array_reply(values, protocol))
            wire.finish()
    finally:
        if wire is not None:
            wire.close()
        server.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--timeout-seconds", type=float, default=180.0)
    parser.add_argument("--plan-only", action="store_true")
    args = parser.parse_args()
    if args.plan_only:
        print(json.dumps(plan(), indent=2))
        return 0
    if args.binary is None or args.output is None:
        parser.error("--binary and --output are required unless --plan-only is used")
    binary, output = args.binary.resolve(), args.output.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        parser.error("--binary must be an existing executable")
    if not math.isfinite(args.timeout_seconds) or args.timeout_seconds <= 0:
        parser.error("--timeout-seconds must be finite and positive")
    if output.exists() and (not output.is_dir() or any(output.iterdir())):
        parser.error("--output must be new or empty; evidence will not be overwritten")
    output.mkdir(parents=True, exist_ok=True)
    budget = Budget(args.timeout_seconds)
    report = Report(output, binary, budget)
    report.data["timeout_seconds"] = args.timeout_seconds
    report.save()

    def interrupted(number, _frame):
        # Defer raising until an owned operation boundary so Popen's child is
        # assigned and therefore always available to the cleanup owner.
        budget.interrupted = f"received {signal.Signals(number).name}"

    handlers = {number: signal.signal(number, interrupted)
                for number in (signal.SIGTERM, signal.SIGINT)}
    try:
        for mode in MODES:
            for protocol in PROTOCOLS:
                run_cell(binary, output, report, mode, protocol)
        report.check("the declared case count was executed", len(report.data["cases"]) == EXPECTED_CASES)
        report.check("the declared command count was executed", report.data["commands"] == EXPECTED_COMMANDS)
        report.check("the declared exchange count was executed", report.data["exchanges"] == EXPECTED_EXCHANGES)
        report.data["complete"] = True
    except BaseException as error:
        report.data["aborted"] = {"at": now(), "error_type": type(error).__name__,
                                  "reason": str(error), "traceback": traceback.format_exc()}
        report.event("suite_stopped", error_type=type(error).__name__, reason=str(error))
    finally:
        for owner in report.owners:
            try:
                owner.close()
            except Exception as error:
                report.data.setdefault("cleanup_errors", []).append(repr(error))
        report.data["finished_at"] = now()
        report.save()
        report.events.close()
        for number, handler in handlers.items():
            signal.signal(number, handler)
    print(json.dumps({"report": str(output / "report.json"), "complete": report.data["complete"],
                      **report.data["counts"], "commands": report.data["commands"],
                      "exchanges": report.data["exchanges"]}))
    return int(not report.data["complete"] or report.data["counts"]["failed"] != 0
               or bool(report.data.get("cleanup_errors")))


if __name__ == "__main__":
    raise SystemExit(main())
