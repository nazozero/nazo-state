#!/usr/bin/env python3
"""Deterministic I/O gates plus finite progress/crash observations, never benchmarks."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import selectors
import shutil
import signal
import subprocess
import tempfile
import time


class Cancelled(Exception):
    pass


_CANCEL_REQUESTED = None


def request_cancel(signum, _frame):
    # Do not raise inside Popen construction or cleanup before its handle is
    # assigned. Cooperative checks at the bounded I/O waits own the exception.
    global _CANCEL_REQUESTED
    _CANCEL_REQUESTED = signum


def check_cancel():
    if _CANCEL_REQUESTED is not None:
        raise Cancelled(f"controller received signal {_CANCEL_REQUESTED}")


def sha256(path):
    with open(path, "rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def require(condition, description):
    if not condition:
        raise AssertionError(description)


class Session:
    def __init__(self, binary, shim, phase, directory, timeout):
        event_read, event_write = os.pipe()
        release_read, release_write = os.pipe()
        env = os.environ.copy()
        old_preload = env.get("LD_PRELOAD", "")
        env["LD_PRELOAD"] = str(shim) + (":" + old_preload if old_preload else "")
        env.update(NAZO_CP_GATE_PHASE=phase, NAZO_CP_GATE_EVENT_FD=str(event_write),
                   NAZO_CP_GATE_RELEASE_FD=str(release_read))
        self.command = [str(binary), "session", str(directory)]
        self.process = subprocess.Popen(self.command, stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                        pass_fds=(event_write, release_read), env=env)
        os.close(event_write)
        os.close(release_read)
        self.event_read = event_read
        self.release_write = release_write
        self.timeout = timeout
        self.selector = selectors.DefaultSelector()
        self.buffers = {}
        for descriptor, label in ((self.process.stdout.fileno(), "stdout"),
                                  (self.process.stderr.fileno(), "stderr"),
                                  (event_read, "gate")):
            os.set_blocking(descriptor, False)
            self.selector.register(descriptor, selectors.EVENT_READ, label)
            self.buffers[descriptor] = b""
        self.events = []
        self.stderr = []
        self.release_ns = None
        self.release_command = None

    def send(self, command):
        check_cancel()
        self.process.stdin.write((command + "\n").encode())
        self.process.stdin.flush()

    def pump(self, duration):
        check_cancel()
        selected = self.selector.select(max(0.0, duration))
        check_cancel()
        for key, _ in selected:
            chunk = os.read(key.fd, 65536)
            if not chunk:
                self.selector.unregister(key.fd)
                continue
            data = self.buffers[key.fd] + chunk
            lines = data.split(b"\n")
            self.buffers[key.fd] = lines.pop()
            for line in lines:
                if key.data == "stderr":
                    self.stderr.append(line.decode(errors="replace"))
                    continue
                if key.data == "gate":
                    event = {"event": "io_gate", "phase": line.decode()}
                else:
                    event = json.loads(line)
                event["controller_observed_ns"] = time.monotonic_ns()
                self.events.append(event)

    def first(self, event, name=None):
        return next((row for row in self.events if row.get("event") == event
                     and (name is None or row.get("name") == name)), None)

    def wait(self, event, name=None):
        check_cancel()
        deadline = time.monotonic() + self.timeout
        while self.first(event, name) is None:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"missing {event}/{name}; child={self.process.poll()}")
            self.pump(min(remaining, 0.2))
        return self.first(event, name)

    def observe(self, seconds):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            self.pump(min(0.05, deadline - time.monotonic()))

    def release(self, command):
        require(self.release_ns is None, "gate released twice")
        self.pump(0)
        self.release_ns = time.monotonic_ns()
        self.release_command = command
        os.write(self.release_write, command.encode())

    def stop(self):
        self.send("stop")
        self.wait("stopped")
        code = self.process.wait(timeout=self.timeout)
        self.pump(0)
        require(code == 0, f"session exit {code}")

    def kill(self):
        killed_ns = time.monotonic_ns()
        self.process.kill()
        code = self.process.wait(timeout=self.timeout)
        self.pump(0)
        require(code == -9, f"expected SIGKILL, got {code}")
        return killed_ns

    def close(self):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait(timeout=self.timeout)
        self.selector.close()
        for descriptor in (self.event_read, self.release_write):
            os.close(descriptor)
        self.process.stdin.close()
        self.process.stdout.close()
        self.process.stderr.close()


def recover(binary, directory, timeout):
    check_cancel()
    result = subprocess.run([str(binary), "recover", str(directory)], text=True,
                            capture_output=True, timeout=timeout)
    check_cancel()
    require(result.returncode == 0, f"recovery failed: {result.stdout} {result.stderr}")
    rows = [json.loads(line) for line in result.stdout.splitlines()]
    row = next(item for item in rows if item["event"] == "recovered")
    require(row["payloads_valid"] and row["consistent_pair"], "recovered payload/pair failed")
    return row


def trial(binary, shim, variant, action, phase, work_root, timeout):
    directory = Path(tempfile.mkdtemp(prefix=f"u9-io-{variant}-{action}-", dir=work_root))
    record = {"variant": variant, "action": action, "phase": phase,
              "directory": str(directory), "acknowledged_floor": [1, 1, 0],
              "status": "running"}
    session = None
    try:
        session = Session(binary, shim, phase, directory, timeout)
        session.wait("ready")
        require(session.first("setup_ack")["versions"] == [1, 1, 0], "setup ACK wrong")
        session.send("checkpoint first")
        gate = session.wait("io_gate")
        require(gate["phase"] == phase, "wrong intercepted I/O boundary")
        # Probe a public read before introducing any queued writer. Its shard
        # therefore cannot be excluded by a foreground writer in this witness.
        session.send("read before 2")
        session.wait("read_started", "before")
        if variant == "candidate":
            read = session.wait("read_done", "before")
            require(read["ok"] and read["version"] == 0, "reader did not progress correctly")
        else:
            session.observe(0.2)
            require(session.first("read_done", "before") is None,
                    "baseline negative control unexpectedly admitted the gated reader")
        record["read_completed_while_io_gated"] = session.first("read_done", "before") is not None
        session.send("write queued 2")
        session.wait("write_started", "queued")
        if variant == "candidate":
            staged = session.wait("write_staged", "queued")
            require(staged["before"] == [1, 1], "staged writer observed a partial pair")
        if action != "kill":
            session.send("checkpoint second")
            session.wait("cp_started", "second")
        # A finite observation supplements source/committer invariants; missing
        # events alone are not called a proof of a thread's blocking instruction.
        session.observe(0.2)
        require(session.first("write_done", "queued") is None, "writer ACK/error before gate release")
        require(session.first("cp_done", "first") is None, "checkpoint finished while gate held")
        require(session.first("cp_done", "second") is None, "second checkpoint overtook gated journal")

        if action == "kill":
            record["sigkill_monotonic_ns"] = session.kill()
            record["recovery"] = recover(binary, directory, timeout)
            require(all(a >= b for a, b in zip(record["recovery"]["versions"], [1, 1, 0])),
                    "SIGKILL recovery lost an acknowledged value")
        else:
            session.release("R" if action == "success" else "E")
            first = session.wait("cp_done", "first")
            write = session.wait("write_done", "queued")
            second = session.wait("cp_done", "second")
            require(write["monotonic_ns"] >= session.release_ns, "observed ACK preceded release")
            if action == "success":
                require(first["ok"] and second["ok"] and write["ack"], "successful flow failed")
                require(session.wait("read_done", "before")["ok"], "initial read failed")
                encoded = [row for row in session.events
                           if row.get("event") == "snapshot_value"
                           and row.get("thread") == "checkpoint:second"]
                versions = {row["key"]: row["version"] for row in encoded}
                require(versions in ({0: 1, 1: 1, 2: 0}, {0: 2, 1: 2, 2: 0}),
                        "second CP omitted a key or encoded a partial/incorrect pair")
                if variant == "candidate":
                    require(versions == {0: 2, 1: 2, 2: 0}, "CP2 missed preceding staged/committed writer")
            else:
                require(not first["ok"] and not second["ok"] and not write["ack"],
                        "I/O failure did not fail closed for all waiters")
                session.send("read failed 2")
                require(not session.wait("read_done", "failed")["ok"], "poisoned store admitted read")
            session.stop()
            record["recovery"] = recover(binary, directory, timeout)
            expected = [2, 2, 0] if action == "success" else [1, 1, 0]
            require(record["recovery"]["versions"] == expected, "recovery order/payload mismatch")
        record["status"] = "pass"
    except Cancelled as error:
        record["status"] = "cancelled"
        record["error"] = str(error)
    except Exception as error:
        record["status"] = "fail"
        record["error"] = f"{type(error).__name__}: {error}"
    finally:
        if session is not None:
            record.update(command=session.command, events=session.events, stderr=session.stderr,
                          release_monotonic_ns=session.release_ns,
                          release_command=session.release_command,
                          exit_code_before_cleanup=session.process.poll())
            session.close()
            record["exit_code"] = session.process.returncode
        if record["status"] == "pass":
            shutil.rmtree(directory)
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--shim", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--work-root", type=Path, required=True)
    parser.add_argument("--timeout", type=float, default=10.0)
    args = parser.parse_args()
    require(0 < args.timeout <= 60, "timeout must be positive and at most 60 seconds")
    args.output.mkdir(parents=True, exist_ok=False)
    args.work_root.mkdir(parents=True, exist_ok=True)
    files = {name: {"path": str(getattr(args, name).resolve()),
                    "sha256": sha256(getattr(args, name))}
             for name in ("candidate", "baseline", "shim")}
    require(files["candidate"]["sha256"] != files["baseline"]["sha256"],
            "baseline and candidate must be independently built source variants")
    plan = [(variant, action, phase) for variant in ("baseline", "candidate")
            for action, phase in (("success", "before-sync"), ("error", "before-sync"),
                                  ("kill", "before-sync"), ("kill", "after-sync"),
                                  ("kill", "after-rename"))]
    manifest = {"schema": "u9-public-io-correctness-v2", "files": files, "plan": plan,
                "controller_sha256": sha256(__file__), "timeout_seconds": args.timeout,
                "purpose": "correctness/progress; no latency or physical power-loss claim"}
    (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    for signum in (signal.SIGINT, signal.SIGTERM):
        signal.signal(signum, request_cancel)
    records = []
    with (args.output / "cases.jsonl").open("x") as stream:
        for variant, action, phase in plan:
            if _CANCEL_REQUESTED is not None:
                break
            record = trial(Path(files[variant]["path"]), Path(files["shim"]["path"]),
                           variant, action, phase, args.work_root, args.timeout)
            records.append(record)
            stream.write(json.dumps(record, separators=(",", ":")) + "\n")
            stream.flush()
            os.fsync(stream.fileno())
            print(json.dumps({key: record[key] for key in ("variant", "action", "phase", "status")}),
                  flush=True)
    summary = {"planned": len(plan), "completed": len(records),
               "passed": sum(row["status"] == "pass" for row in records),
               "all_passed": len(records) == len(plan) and all(row["status"] == "pass" for row in records),
               "cancellation_requested": _CANCEL_REQUESTED,
               "manifest_sha256": sha256(args.output / "manifest.json"),
               "cases_sha256": sha256(args.output / "cases.jsonl")}
    (args.output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps(summary), flush=True)
    return 0 if summary["all_passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
