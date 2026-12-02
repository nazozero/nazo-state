#!/usr/bin/env python3
"""Event-controlled V1/V5/V7 checks. Frozen library, external syscall shim.

Blocking is proved by the named child TID entering a kernel futex wait, not by
waiting a fixed duration and assuming an operation started. No benchmark data.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import selectors
import shutil
import subprocess
import time


class Child:
    def __init__(self, binary, probe, directory, mode, contract):
        self.events = []
        self.used = set()
        read_event, write_event = os.pipe()
        read_release, self.release_fd = os.pipe()
        env = dict(os.environ, LD_PRELOAD=str(probe), CONTROL_DIR=str(directory), CONTROL_MODE=mode,
                   EVENT_FD=str(write_event), RELEASE_FD=str(read_release), CONTRACT=contract)
        self.p = subprocess.Popen([str(binary), str(directory)], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, text=True, bufsize=1, env=env, pass_fds=(write_event, read_release))
        os.close(write_event)
        os.close(read_release)
        self.side = os.fdopen(read_event)
        self.selector = selectors.DefaultSelector()
        self.selector.register(self.side, selectors.EVENT_READ)
        self.selector.register(self.p.stdout, selectors.EVENT_READ)
        self.buffers = {}

    def pump(self):
        for key, _ in self.selector.select(0.01):
            data = os.read(key.fd, 65536)
            if data:
                pending = self.buffers.get(key.fd, b"") + data
                lines = pending.split(b"\n")
                self.buffers[key.fd] = lines.pop()
                self.events.extend(json.loads(line) for line in lines if line)
            else:
                self.selector.unregister(key.fileobj)
        assert self.p.poll() is None, self.p.stderr.read()

    def wait(self, name):
        until = time.monotonic() + 15
        while time.monotonic() < until:
            for i, e in enumerate(self.events):
                if i not in self.used and e["event"] == name:
                    self.used.add(i)
                    return e
            self.pump()
        raise RuntimeError(f"missing event {name}: {self.events}")

    def command(self, cmd):
        self.p.stdin.write(cmd + "\n")
        self.p.stdin.flush()

    def blocked(self, label):
        started = self.wait(label + "-start")
        until = time.monotonic() + 15
        while time.monotonic() < until:
            assert not any(e["event"] == label + "-done" for e in self.events), label
            path = Path(f"/proc/{self.p.pid}/task/{started['tid']}/wchan")
            wchan = path.read_text().strip()
            syscall = path.with_name("syscall").read_text().strip()
            fields = syscall.split()
            # This x86_64 guest masks kernel symbols (wchan=0), but exposes
            # the actual blocked syscall. FUTEX_WAIT[_BITSET] is 0/9.
            futex_wait = (os.uname().machine == "x86_64" and len(fields) >= 3
                          and fields[0] == "202" and (int(fields[2], 0) & 127) in (0, 9))
            if "futex" in wchan or futex_wait:
                evidence = {"event": label + "-kernel-wait", "tid": started["tid"], "wchan": wchan, "syscall": syscall, "ns": time.monotonic_ns()}
                self.events.append(evidence)
                return evidence
            self.pump()
        raise RuntimeError(f"{label} never reached futex wait")

    def release(self):
        os.write(self.release_fd, b"1")
        self.wait("released")

    def close(self):
        if self.p.poll() is None:
            self.p.kill()
        self.p.wait(timeout=5)
        os.close(self.release_fd)
        self.selector.close()
        self.side.close()


def case(binary, probe, out, name, mode, contract="write"):
    directory = out / name / "original"
    directory.mkdir(parents=True)
    child = Child(binary, probe, directory, mode, contract)
    result = {"case": name, "contract": contract, "passed": False}
    try:
        keys = [child.wait(f"key{i}") for i in range(3)]
        assert len({k["extra"] for k in keys}) == 3
        ready = child.wait("ready")
        old_inode = ready["extra"]
        (directory / "armed").write_text("1")
        if name in ("write-before-publish", "sync-before-publish"):
            child.command("put1 2")
            child.wait("held")
            child.command("read")
            child.blocked("read")
            child.command("cold")
            assert child.wait("cold-done")["value"] == 9
            assert not any(e["event"] == "put1-done" for e in child.events)
            if contract == "write":
                child.command("capture")
                assert child.wait("capture")["value"] == ready["value"]
            child.release()
            child.wait("put1-done")
            observed = child.wait("read-done")
            assert (observed["value"], observed["extra"]) == (2, 2)
            expected = 2
        elif name == "fixed-completed-prefix":
            child.command("barrier1")
            child.wait("held")
            child.command("put1 2")
            child.blocked("put1")
            child.command("capture")
            assert child.wait("capture")["value"] == ready["value"]
            child.command("barrier2")
            child.blocked("barrier2")
            child.release()
            assert child.wait("barrier1-done")["value"] == ready["value"]
            assert child.wait("barrier2-done")["value"] == ready["value"]
            child.wait("put1-done")
            child.command("capture")
            assert child.wait("capture")["value"] > ready["value"]
            expected = 2
        elif name == "barrier-before-checkpoint":
            child.command("barrier1")
            child.wait("held")
            child.command("checkpoint")
            child.blocked("checkpoint")
            child.command("cold")
            child.blocked("cold")
            child.release()
            child.wait("barrier1-done")
            cp = child.wait("checkpoint-done")
            assert cp["extra"] != old_inode
            child.wait("cold-done")
            expected = 1
        else:
            child.command("checkpoint")
            child.wait("held")
            new_inode = (directory / "state.wal").stat().st_ino
            assert new_inode != old_inode
            child.command("barrier1")
            child.blocked("barrier1")
            child.release()
            child.wait("checkpoint-done")
            child.wait("barrier1-done")
            assert any(e["event"] == "fdatasync-return" and e["inode"] == new_inode and e["result"] == 0 for e in child.events)
            expected = 1
        if contract == "write":
            if "checkpoint" in name:
                child.command("put2 3")
                child.wait("put2-done")
                expected = 3
            child.command("oldbarrier")
            assert child.wait("oldbarrier-done")["value"] == ready["value"]
            child.command("barrierfinal")
            assert child.wait("barrierfinal-done")["value"] > ready["value"]
        # Independent supervisor kills without Drop, then copies before first open.
        child.p.kill()
        assert child.p.wait(timeout=5) == -9
        wal = directory / "state.wal"
        result["wal_sha256_before_reopen"] = hashlib.sha256(wal.read_bytes()).hexdigest()
        recovered = directory.parent / "reopen-copy"
        shutil.copytree(directory, recovered)
        check = subprocess.run([str(binary), str(recovered), "verify", str(keys[0]["value"]), str(keys[1]["value"]), str(expected)], capture_output=True, text=True, timeout=10, env=dict(os.environ, CONTRACT=contract))
        result["reopen_exit"] = check.returncode
        assert check.returncode == 0, check.stderr
        result.update(passed=True, expected=expected, keys=keys, events=child.events, reopen=check.stdout)
    except Exception as error:
        result.update(error=str(error), events=child.events)
        raise
    finally:
        child.close()
        (directory.parent / "receipt.json").write_text(json.dumps(result, indent=2) + "\n")
    return result


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--probe", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=False)
    results = []
    for name, mode, contract in [("write-before-publish", "payload", "write"), ("sync-before-publish", "sync", "sync"), ("fixed-completed-prefix", "sync", "write"), ("barrier-before-checkpoint", "sync", "write"), ("checkpoint-before-barrier", "directory", "write")]:
        results.append(case(a.binary.resolve(), a.probe.resolve(), a.out.resolve(), name, mode, contract))
        print(name, "PASS", flush=True)
    receipt = {"candidate": "3c439011f05ada6fac7a11abcede1ac4f17c712d", "binary_sha256": hashlib.sha256(a.binary.read_bytes()).hexdigest(), "probe_sha256": hashlib.sha256(a.probe.read_bytes()).hexdigest(), "cases": results, "scope": "Five deterministic OS-live concurrency controls; not physical power-loss, timing or universal lifecycle proof."}
    (a.out / "summary.json").write_text(json.dumps(receipt, indent=2) + "\n")


if __name__ == "__main__":
    main()
