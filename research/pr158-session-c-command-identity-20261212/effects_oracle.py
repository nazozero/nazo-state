#!/usr/bin/env python3
"""Common real-TCP oracle for removing a redundant native effects scope.

Run this unchanged against each frozen ELF. Each case has its own externally
timed process group; workload requests/replies and replication frames remain in
JSONL. This is a correctness oracle, not a throughput benchmark. Sync recovery
uses the final SET ACK alone; Write recovery uses an explicit NZSYNC ACK. Two
additional RESP2 cases inject EIO before the first armed WAL frame is written.
"""

import argparse
from contextlib import ExitStack, closing, contextmanager
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import signal
import shutil
import subprocess
import sys
import time
import traceback


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "redis_compat"))
from client_replies import frame  # noqa: E402
from monitor import normalize as monitor_normalize  # noqa: E402
from replication_offsets import Replica, info, offset  # noqa: E402
from wire import Connection, recording  # noqa: E402

# This existing fixture returns the owned child process and always SIGKILLs it
# on exit, so a successful reopen cannot be credited to orderly shutdown.
_spec = importlib.util.spec_from_file_location(
    "existing_write_contract_fixture",
    ROOT / "crates/nazo-state-server/tests/linux/write_contract.py",
)
_fixture = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_fixture)


@contextmanager
def native_server(binary, args, directory, phase, env=None):
    with _fixture.server(binary, args, env) as (process, address):
        try:
            yield process, address
        finally:
            if process.poll() is None:
                process.kill()
            process.wait(timeout=5)
            # Direct pipe-to-file copying retains server errors without passing
            # stderr through a model, an archive, or a large summary field.
            with (directory / f"{phase}.server.stderr.log").open("wb") as saved:
                shutil.copyfileobj(process.stderr, saved, length=65536)


def raw(words):
    return [word if isinstance(word, bytes) else str(word).encode() for word in words]


def bulk(value):
    return ["$", value.hex()]


def integer(value):
    return [":", str(value)]


def null(protocol):
    return ["$", None] if protocol == 2 else ["_", ""]


class Trace:
    def __init__(self, directory):
        self.file = (directory / "observations.jsonl").open("x")
        self.requests = self.checks = self.frames = 0

    def emit(self, kind, **value):
        self.file.write(json.dumps(dict(kind=kind, **value), sort_keys=True) + "\n")
        self.file.flush()

    def check(self, label, actual, expected=True):
        self.checks += 1
        passed = actual == expected
        self.emit("assertion", label=label, actual=actual, expected=expected, passed=passed)
        if not passed:
            raise AssertionError(f"{label}: actual={actual!r}, expected={expected!r}")

    def close(self):
        self.file.close()


class Logged(Connection):
    def __init__(self, port, protocol, trace, label):
        self.trace, self.label = trace, label
        super().__init__(port, protocol)

    def request(self, *words):
        self.trace.requests += 1
        self.trace.emit("request", client=self.label, words_hex=[w.hex() for w in raw(words)])
        try:
            result = super().request(*words)
        except BaseException as error:
            self.trace.emit("transport-error", client=self.label, error=repr(error))
            raise
        self.trace.emit("response", client=self.label, response=result)
        return result

    def pipeline(self, commands, expected):
        self.trace.requests += len(commands)
        self.trace.emit("pipeline-request", client=self.label,
                        commands_hex=[[w.hex() for w in raw(c)] for c in commands])
        self.sock.sendall(b"".join(frame(command) for command in commands))
        for index, (command, wanted) in enumerate(zip(commands, expected, strict=True)):
            result = self.read()
            self.trace.emit("pipeline-response", client=self.label, index=index,
                            command_hex=[w.hex() for w in raw(command)], response=result)
            self.trace.check(f"pipeline/{index}/{raw(command)[0].decode()}", result, wanted)


def consume(replica, control, trace, label):
    before, target = replica.offset, offset(control)
    commands = replica.consume(target)
    trace.emit("replication-boundary", label=label, before=before, target=target,
               after=replica.offset, frame_count=len(commands))
    for command in commands:
        trace.frames += 1
        trace.emit("replication-frame", label=label, words_hex=[word.hex() for word in command])
    return commands


def acknowledge(replica, control, trace, label):
    commands = consume(replica, control, trace, label)
    target = replica.offset
    replica.ack(target)
    trace.emit("replica-ack", label=label, offset=target)
    deadline = time.monotonic() + 4
    while time.monotonic() < deadline:
        values = info(control)
        acknowledged = any(
            int(dict(part.split("=", 1) for part in value.split(","))["offset"]) >= target
            for key, value in values.items() if key.startswith("slave") and key[5:].isdigit()
        )
        if acknowledged:
            trace.check(label + "/ack-observed", True)
            return commands
        time.sleep(.005)
    raise TimeoutError(f"replica ACK {target} not visible in INFO")


def one_occurrence(trace, label, commands, verb, key):
    trace.check(label, sum(command[:2] == [verb, key] for command in commands), 1)


def expire_without_read(writer, replica, control, trace, key):
    # DEBUG disables active reclamation. Do not GET/PTTL the key before the
    # mutating command: that would erase the physical predecessor being tested.
    deadline = time.time_ns() // 1_000_000 + 250
    trace.check("expiry/seed", writer.request("SET", key, "41", "PXAT", deadline), ["+", "OK"])
    consume(replica, control, trace, "expiry-seed")
    remaining = (deadline + 30 - time.time_ns() // 1_000_000) / 1000
    if remaining > 0:
        time.sleep(remaining)
    trace.emit("expiry-deadline", key_hex=key.hex(), deadline_unix_ms=deadline,
               observed_unix_ms=time.time_ns() // 1_000_000)


def exercise(binary, directory, mode, protocol, trace):
    args = [] if mode == "memory" else [str(directory / "data"), mode]
    # The reused native fixture does not enable DEBUG itself. This local-only
    # control is required to preserve an expired physical predecessor until
    # the mutating command; ordinary background expiration would erase it.
    args += ["--enable-debug-command", "local"]
    binary_key = b"effect\x00\xff"
    final_binary = b"final\x00\xff"
    keys = [binary_key, b"counter", b"expired-incr", b"expired-nx", b"tx", b"lua",
            b"lua-error", b"observed", b"other-unacked", b"dangling"]
    values = [bulk(final_binary), bulk(b"9"), bulk(b"1"), bulk(b"after"), bulk(b"11"),
              bulk(b"11"), bulk(b"9"), bulk(b"1"), bulk(b"pending"), null(protocol)]
    with native_server(binary, args, directory, "live") as (process, (_, port)):
        trace.emit("server", phase="live", pid=process.pid, port=port, mode=mode,
                   protocol=protocol, startup_args=args)
        with ExitStack() as stack:
            control = stack.enter_context(closing(Logged(port, protocol, trace, "control")))
            writer = stack.enter_context(closing(Logged(port, protocol, trace, "writer")))
            other = stack.enter_context(closing(Logged(port, protocol, trace, "other")))
            with recording() as handshake:
                replica = stack.enter_context(closing(Replica(port)))
            for observation in handshake:
                trace.emit("replica-handshake", observation=observation)
            trace.emit("psync", fullresync_validated=True, initial_offset=replica.offset,
                       initial_ack=replica.offset)
            trace.check("warmup", control.request("SET", "warmup", "v"), ["+", "OK"])
            acknowledge(replica, control, trace, "warmup")
            for connection in (writer, other):
                trace.check("select/db7", connection.request("SELECT", 7), ["+", "OK"])

            commands = [
                ("SET", binary_key, b"first\x00\xff"), ("GET", binary_key),
                ("MGET", binary_key, "missing"), ("SET", "counter", 0),
                ("INCR", "counter"), ("GET", "counter"),
                ("MSET", binary_key, "overwritten", binary_key, final_binary),
                ("SET", "counter", 9), ("MGET", "counter", binary_key),
            ]
            writer.pipeline(commands, [
                ["+", "OK"], bulk(b"first\x00\xff"),
                ["*", [bulk(b"first\x00\xff"), null(protocol)]], ["+", "OK"],
                integer(1), bulk(b"1"), ["+", "OK"], ["+", "OK"],
                ["*", [bulk(b"9"), bulk(final_binary)]],
            ])
            acknowledge(replica, control, trace, "native-pipeline")

            trace.check("other-write", other.request("SET", "other-unacked", "pending"), ["+", "OK"])
            consume(replica, control, trace, "unacknowledged-write")
            before = offset(control)
            trace.check("noop-nx", writer.request("SET", "counter", 100, "NX"), null(protocol))
            trace.check("wrongtype-number", writer.request("INCR", binary_key),
                        ["-", "ERR value is not an integer or out of range"])
            trace.check("invalid-arity", writer.request("MSET", "dangling"),
                        ["-", "ERR wrong number of arguments for 'mset' command"])
            trace.check("read-after-noop", writer.request("GET", "counter"), bulk(b"9"))
            trace.check("read-after-error", writer.request("MGET", binary_key, "dangling"),
                        ["*", [bulk(final_binary), null(protocol)]])
            trace.check("no-new-effects-for-noop-error-read", offset(control), before)
            trace.check("writer-WAIT-keeps-acknowledged-target", writer.request("WAIT", 1, 25), integer(1))
            trace.check("other-WAIT-needs-own-unacknowledged-write", other.request("WAIT", 1, 25), integer(0))
            acknowledge(replica, control, trace, "after-wait")

            trace.check("disable-active-expiry", control.request("DEBUG", "SET-ACTIVE-EXPIRE", 0), ["+", "OK"])
            expire_without_read(writer, replica, control, trace, b"expired-incr")
            trace.check("expired-predecessor-INCR", writer.request("INCR", "expired-incr"), integer(1))
            expired_frames = consume(replica, control, trace, "expired-incr")
            one_occurrence(trace, "one-expired-INCR", expired_frames, b"INCR", b"expired-incr")
            deletion = next((i for i, c in enumerate(expired_frames) if c == [b"DEL", b"expired-incr"]), None)
            increment = next((i for i, c in enumerate(expired_frames) if c == [b"INCR", b"expired-incr"]), None)
            trace.check("expired-predecessor-DEL-before-INCR",
                        deletion is not None and increment is not None and deletion < increment)
            expire_without_read(writer, replica, control, trace, b"expired-nx")
            trace.check("expired-predecessor-SET-NX", writer.request("SET", "expired-nx", "after", "NX"), ["+", "OK"])
            nx_frames = consume(replica, control, trace, "expired-nx")
            trace.check("SET-NX-publishes-accepted-afterimage", any(
                c[:2] == [b"RESTORE", b"expired-nx"] for c in nx_frames))
            trace.check("SET-NX-value", writer.request("GET", "expired-nx"), bulk(b"after"))
            trace.check("restore-active-expiry", control.request("DEBUG", "SET-ACTIVE-EXPIRE", 1), ["+", "OK"])

            writer.pipeline([
                ("MULTI",), ("SET", "tx", 10), ("INCR", "tx"), ("GET", "tx"), ("EXEC",),
            ], [["+", "OK"], ["+", "QUEUED"], ["+", "QUEUED"], ["+", "QUEUED"],
                ["*", [["+", "OK"], integer(11), bulk(b"11")]]])
            tx_frames = consume(replica, control, trace, "exec-control")
            one_occurrence(trace, "EXEC-one-SET", tx_frames, b"SET", b"tx")
            one_occurrence(trace, "EXEC-one-INCR", tx_frames, b"INCR", b"tx")
            script = "redis.call('SET',KEYS[1],'10');redis.call('INCR',KEYS[1]);return redis.call('GET',KEYS[1])"
            trace.check("lua-control", writer.request("EVAL", script, 1, "lua"), bulk(b"11"))
            lua_frames = consume(replica, control, trace, "lua-control")
            one_occurrence(trace, "Lua-one-SET", lua_frames, b"SET", b"lua")
            one_occurrence(trace, "Lua-one-INCR", lua_frames, b"INCR", b"lua")
            failed_script = "redis.call('SET',KEYS[1],'8');redis.call('INCR',KEYS[1]);return redis.call('NO_SUCH_ORACLE_COMMAND')"
            failed = writer.request("EVAL", failed_script, 1, "lua-error")
            trace.check("lua-partial-error", failed[0], "-")
            trace.check("lua-accepted-prefix", writer.request("GET", "lua-error"), bulk(b"9"))
            failed_frames = consume(replica, control, trace, "lua-accepted-prefix")
            one_occurrence(trace, "Lua-error-one-SET", failed_frames, b"SET", b"lua-error")
            one_occurrence(trace, "Lua-error-one-INCR", failed_frames, b"INCR", b"lua-error")

            # Reuse the fourth client slot for MONITOR; no extra listener or
            # workload threads are needed for the order/no-duplicate control.
            trace.check("monitor-start", other.request("MONITOR"), ["+", "OK"])
            writer.pipeline([("SET", "observed", 0), ("INCR", "observed"),
                             ("GET", "observed"), ("ECHO", "effects-oracle-end")],
                            [["+", "OK"], integer(1), bulk(b"1"), bulk(b"effects-oracle-end")])
            observed = []
            for _ in range(32):
                event = other.read()
                trace.emit("monitor-frame", response=event)
                normalized = monitor_normalize(event)
                if normalized[0] == "monitor":
                    observed.append(normalized)
                    if normalized[-1] == '"ECHO" "effects-oracle-end"':
                        break
            trace.check("MONITOR-native-once-and-in-order", observed, [
                ["monitor", 7, "client", '"SET" "observed" "0"'],
                ["monitor", 7, "client", '"INCR" "observed"'],
                ["monitor", 7, "client", '"GET" "observed"'],
                ["monitor", 7, "client", '"ECHO" "effects-oracle-end"'],
            ])
            trace.check("live-final-values", writer.request("MGET", *keys), ["*", values])
            trace.check("db0-cannot-alias-db7", control.request("GET", binary_key), null(protocol))
            acknowledge(replica, control, trace, "final-observed-prefix")
            trace.check("last-SET-ACK", writer.request("SET", "ack-only-marker", "accepted"), ["+", "OK"])
            if mode == "write":
                trace.check("Write-explicit-sync-ACK", writer.request("NZSYNC"), ["+", "OK"])
            # No subsequent command can synchronize the Sync ACK-only witness.
            process.kill()
            process.wait(timeout=5)
            trace.emit("process-killed", pid=process.pid, returncode=process.returncode,
                       last_ack="NZSYNC" if mode == "write" else "SET",
                       stream_coverage="through final-observed-prefix; excludes final marker")

    reopened = mode != "memory"
    if reopened:
        with native_server(binary, args, directory, "reopen") as (process, (_, port)):
            trace.emit("server", phase="reopen", pid=process.pid, port=port, mode=mode,
                       protocol=protocol, startup_args=args)
            with closing(Logged(port, protocol, trace, "reopened")) as reader:
                trace.check("reopen-select", reader.request("SELECT", 7), ["+", "OK"])
                trace.check("ACK-prefix-reopens", reader.request("MGET", *keys, "ack-only-marker"),
                            ["*", values + [bulk(b"accepted")]])
                for key in ("expired-incr", "expired-nx"):
                    trace.check("reopen-cleared-TTL/" + key, reader.request("PTTL", key), integer(-1))
                trace.check("reopen-db0-select", reader.request("SELECT", 0), ["+", "OK"])
                trace.check("reopen-no-db-alias", reader.request("GET", binary_key), null(protocol))
    return reopened


def fault_exercise(binary, directory, mode, shim, trace):
    """Exercise Plain Engine Err with replication already active, not syntax Err."""
    data = directory / "data"
    args = [str(data), mode]
    env = dict(os.environ, LD_PRELOAD=str(shim), NAZO_WRITE_DIR=str(data), NAZO_WRITE_PHASE="eio")
    accepted = b"durable\x00prefix"
    with native_server(binary, args, directory, "eio-live", env) as (process, (_, port)):
        trace.emit("server", phase="eio-live", pid=process.pid, port=port, mode=mode,
                   protocol=2, fault_phase="eio", shim=str(shim))
        with ExitStack() as stack:
            control = stack.enter_context(closing(Logged(port, 2, trace, "control")))
            writer = stack.enter_context(closing(Logged(port, 2, trace, "writer")))
            with recording() as handshake:
                replica = stack.enter_context(closing(Replica(port)))
            for observation in handshake:
                trace.emit("replica-handshake", observation=observation)
            trace.emit("psync", fullresync_validated=True, initial_offset=replica.offset,
                       initial_ack=replica.offset)
            trace.check("accepted-prefix-SET-ACK", writer.request("SET", "accepted", accepted), ["+", "OK"])
            if mode == "write":
                trace.check("accepted-prefix-NZSYNC-ACK", writer.request("NZSYNC"), ["+", "OK"])
            prefix = acknowledge(replica, control, trace, "durable-accepted-prefix")
            one_occurrence(trace, "accepted-prefix-replicated-once", prefix, b"SET", b"accepted")
            trace.check("fixture-unarmed-before-failure", (data / "events").exists(), False)
            (data / "armed").write_bytes(b"1")
            trace.emit("fault-armed", path=str(data / "armed"), phase="eio",
                       boundary="before any byte of the first armed state.wal frame")
            commands = [("SET", "doomed", "must-not-persist"),
                        ("SET", "suffix", "must-not-execute")]
            trace.requests += len(commands)
            trace.emit("pipeline-request", client="writer",
                       commands_hex=[[word.hex() for word in raw(command)] for command in commands])
            writer.sock.sendall(b"".join(frame(command) for command in commands))
            response = writer.read()
            trace.emit("pipeline-response", client="writer", index=0, response=response)
            trace.check("plain-storage-EIO-reply", response, ["-", "MISCONF storage operation failed"])
            # Actual EOF is a positive closure observation. A socket timeout is
            # an oracle failure, never evidence that the suffix was suppressed.
            eof = writer.reader.read(1)
            trace.emit("pipeline-end", client="writer", actual_eof=eof == b"", trailing_hex=eof.hex())
            trace.check("failed-pipeline-closes-before-suffix-reply", eof == b"")
            events = (data / "events").read_text()
            trace.emit("fault-events", content=events)
            trace.check("first-WAL-header-EIO-really-fired", events.splitlines(), ["header-fault"])
            trace.emit("replication-observation-limit", last_consumed_and_acked_offset=replica.offset,
                       post_fault_stream="not sampled: poisoned storage need not provide a usable offset; no absence claim")
            process.kill()
            process.wait(timeout=5)
            trace.emit("process-killed", pid=process.pid, returncode=process.returncode,
                       after="MISCONF, actual client EOF, and fixture header-fault receipt")
    # Deliberately omit the preload and fault environment on reopening.
    with native_server(binary, args, directory, "eio-reopen") as (process, (_, port)):
        trace.emit("server", phase="eio-reopen", pid=process.pid, port=port, mode=mode, protocol=2)
        with closing(Logged(port, 2, trace, "reopened")) as reader:
            trace.check("EIO-reopen-keeps-only-accepted-prefix",
                        reader.request("MGET", "accepted", "doomed", "suffix"),
                        ["*", [bulk(accepted), null(2), null(2)]])
    return True


def worker(args):
    directory = args.output.resolve()
    trace = Trace(directory)
    result = dict(mode=args.mode, protocol=args.protocol, gate="eio" if args.fault_eio else "ordinary", ok=False)
    try:
        if args.fault_eio:
            result["reopened"] = fault_exercise(str(args.server.resolve()), directory, args.mode, args.shim.resolve(), trace)
        else:
            result["reopened"] = exercise(str(args.server.resolve()), directory, args.mode, args.protocol, trace)
        result["ok"] = True
    except BaseException as error:
        result["error"] = repr(error)
        trace.emit("exception", error=repr(error), traceback=traceback.format_exc())
        traceback.print_exc()
    finally:
        result.update(assertions=trace.checks, requests=trace.requests, replication_frames=trace.frames)
        (directory / "result.json").write_text(json.dumps(result, indent=2) + "\n")
        trace.close()
    print(json.dumps(result, sort_keys=True), flush=True)
    return 0 if result["ok"] else 1


def digest(path):
    result = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            result.update(block)
    return result.hexdigest()


def stop_group(process):
    # The worker owns a fresh process group, including every server it starts.
    try:
        os.killpg(process.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    try:
        process.wait(timeout=2)
    except subprocess.TimeoutExpired:
        pass
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    process.wait(timeout=5)


def build_fault_shim(output):
    directory = output / "fault-fixture"
    directory.mkdir()
    source = ROOT / "tools/acceptance/write_contract_probe.c"
    shim = directory / "write_contract_probe.so"
    command = ["cc", "-Wall", "-Wextra", "-Werror", "-std=c11", "-shared", "-fPIC", "-O2",
               str(source), "-o", str(shim)]
    receipt = dict(source=str(source), source_sha256=digest(source), command=command, external_timeout=False)
    try:
        with (directory / "build.stdout.log").open("wb") as stdout, (directory / "build.stderr.log").open("wb") as stderr:
            process = subprocess.Popen(command, stdout=stdout, stderr=stderr, start_new_session=True)
            try:
                process.wait(timeout=30)
            except subprocess.TimeoutExpired:
                receipt["external_timeout"] = True
            finally:
                stop_group(process)
            receipt["returncode"] = process.returncode
        if receipt["external_timeout"] or receipt["returncode"] != 0:
            raise RuntimeError("existing WAL fault fixture compilation failed; see fault-fixture logs")
        receipt["shim_sha256"] = digest(shim)
        return shim
    except BaseException as error:
        receipt["error"] = repr(error)
        raise
    finally:
        (directory / "build.json").write_text(json.dumps(receipt, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--server", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--case-timeout", type=float, default=120)
    parser.add_argument("--worker", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--mode", choices=("memory", "write", "sync"), help=argparse.SUPPRESS)
    parser.add_argument("--protocol", type=int, choices=(2, 3), help=argparse.SUPPRESS)
    parser.add_argument("--fault-eio", action="store_true", help=argparse.SUPPRESS)
    parser.add_argument("--shim", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if not args.server.is_file() or args.case_timeout <= 0:
        parser.error("--server must exist and --case-timeout must be positive")
    if args.worker:
        if args.mode is None or args.protocol is None:
            parser.error("internal worker requires mode and protocol")
        if args.fault_eio and (args.mode not in ("write", "sync") or args.protocol != 2
                              or args.shim is None or not args.shim.is_file()):
            parser.error("EIO worker requires Write/Sync, RESP2, and a built shim")
        return worker(args)

    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    summary = dict(server=str(args.server.resolve()), server_sha256=digest(args.server),
                   oracle_sha256=digest(Path(__file__)), cases=[])
    try:
        shim = build_fault_shim(output)
    except BaseException as error:
        summary.update(ok=False, setup_error=repr(error))
        (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
        print(json.dumps(dict(ok=False, setup_error=repr(error), output=str(output))), flush=True)
        return 1
    matrix = [(mode, protocol, False) for mode in ("memory", "write", "sync") for protocol in (2, 3)]
    matrix.extend((mode, 2, True) for mode in ("write", "sync"))
    for mode, protocol, fault_eio in matrix:
        gate = "eio" if fault_eio else "ordinary"
        case = output / (f"{mode}-resp{protocol}-eio" if fault_eio else f"{mode}-resp{protocol}")
        case.mkdir()
        command = [sys.executable, str(Path(__file__).resolve()), "--worker",
                   "--server", str(args.server.resolve()), "--output", str(case),
                   "--mode", mode, "--protocol", str(protocol)]
        if fault_eio:
            command.extend(["--fault-eio", "--shim", str(shim)])
        timed_out = False
        with (case / "worker.stdout.log").open("wb") as stdout, (case / "worker.stderr.log").open("wb") as stderr:
            process = subprocess.Popen(command, stdout=stdout, stderr=stderr, start_new_session=True)
            try:
                process.wait(timeout=args.case_timeout)
            except subprocess.TimeoutExpired:
                timed_out = True
            finally:
                stop_group(process)
        result_path = case / "result.json"
        result = json.loads(result_path.read_text()) if result_path.exists() else dict(
            mode=mode, protocol=protocol, gate=gate, ok=False, error="worker produced no result")
        result.update(external_timeout=timed_out, worker_returncode=process.returncode)
        if timed_out or process.returncode != 0:
            result["ok"] = False
        summary["cases"].append(result)
        (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
        print(json.dumps(result, sort_keys=True), flush=True)
    summary["ok"] = all(case["ok"] for case in summary["cases"])
    (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps(dict(ok=summary["ok"], cases=len(summary["cases"]), output=str(output))), flush=True)
    return 0 if summary["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
