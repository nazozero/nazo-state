#!/usr/bin/env python3
"""Verify WAL errors and kill/recovery at exact frame boundaries on Linux."""
import argparse
import errno
import hashlib
import json
import os
from pathlib import Path
import signal
import struct
import subprocess
import tempfile
import time
import zlib

from cargo_tests import harness, persistence_test


def sha(data):
    return hashlib.sha256(data).hexdigest()


def inspect(wal):
    data = wal.read_bytes()
    assert data[:8] == b"NZSTLOG1"
    at, complete = 8, 0
    while len(data) - at >= 20:
        size, inverse, crc = struct.unpack_from("<QQI", data, at)
        assert inverse == size ^ 0xffffffffffffffff
        if size + 20 > len(data) - at:
            break
        payload = data[at + 20:at + 20 + size]
        assert zlib.crc32(payload) == crc
        at += 20 + size
        complete += 1
    return {"bytes": len(data), "sha256": sha(data), "complete": complete, "tail_bytes": len(data) - at}


def check(test_binary, shim, directory, op, phase):
    src = directory / "state.wal"
    event_file = directory / "events"
    expected_errno = errno.EIO if phase == "eio-postsync" else errno.ENOSPC
    env = dict(os.environ, NAZO_OWNED_FAULT_DIR=str(directory), NAZO_OWNED_WAL=str(src),
               NAZO_OWNED_OP=op, NAZO_OWNED_PHASE=phase, NAZO_OWNED_ERRNO=str(expected_errno),
               NAZO_OWNED_EVENTS=str(event_file), NAZO_OWNED_ARMED=str(directory / "armed"),
               LD_PRELOAD=str(shim))
    args = [test_binary, "--exact", "owned_many_fault_worker", "--ignored", "--nocapture", "--test-threads=1"]
    kill_case = phase.startswith("kill-") or phase == "ack"
    proc = subprocess.Popen(args, env=env, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    try:
        if kill_case:
            boundary = directory / "ack" if phase == "ack" else event_file
            deadline = time.monotonic() + 10
            while not boundary.is_file() or not boundary.read_bytes():
                if proc.poll() is not None or time.monotonic() >= deadline:
                    raise RuntimeError(f"{op} {phase} failed to reach {boundary.name}, status {proc.poll()}")
                time.sleep(0.005)
            proc.kill()
        stdout = proc.communicate(timeout=15)[0]
        assert proc.returncode == (-signal.SIGKILL if kill_case else 0), stdout
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    if phase == "ack":
        assert "OWNED-ACK" in stdout
    if not kill_case:
        harness.assert_one_test_passed(stdout)
        assert f"POISON {expected_errno}" in stdout
    events = event_file.read_text().splitlines()
    expected = {
        "enospc-header": ["header-enospc"],
        "enospc-partial": ["payload-partial", "payload-enospc"],
        "eio-postsync": ["real-sync-ok", "postsync-eio"],
        "kill-partial": ["payload-partial"],
        "kill-postsync": ["real-sync-ok"],
        "ack": ["real-sync-ok"],
    }
    assert events == expected[phase], (events, expected[phase])
    before = inspect(src)
    new = phase in ("eio-postsync", "kill-postsync", "ack")
    partial = phase in ("enospc-partial", "kill-partial")
    assert before["complete"] == (2 if new else 1)
    assert (before["tail_bytes"] > 20) == partial
    if not partial:
        assert before["tail_bytes"] == 0
    env.pop("LD_PRELOAD")
    env.update(NAZO_OWNED_PHASE="reopen", NAZO_OWNED_STATE=op if new else "old")
    opened = subprocess.run(args, env=env, text=True, capture_output=True, timeout=15)
    assert opened.returncode == 0 and "RECOVERED " in opened.stdout, (opened.stdout, opened.stderr)
    harness.assert_one_test_passed(opened.stdout)
    after = inspect(src)
    assert after["complete"] == before["complete"] and not after["tail_bytes"]
    assert after["bytes"] == before["bytes"] - before["tail_bytes"]
    return {"operation": op, "phase": phase, "child_status": proc.returncode, "events": events,
            "writer_output": stdout, "before_reopen": before, "after_reopen": after, "reopen_output": opened.stdout}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--test-binary", type=Path)
    parser.add_argument("--data-root", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    a = parser.parse_args()
    binary = a.test_binary.resolve() if a.test_binary else persistence_test("owned_many_durable")
    source = Path(__file__).with_name("owned_many_wal_probe.c")
    record = {"test_elf_sha256": sha(binary.read_bytes()), "probe_c_sha256": sha(source.read_bytes()),
              "driver_sha256": sha(Path(__file__).read_bytes()),
              "filesystem": subprocess.check_output(["findmnt", "-n", "-o", "SOURCE,FSTYPE,OPTIONS", "-T", str(a.data_root)], text=True).strip(),
              "cases": []}
    with tempfile.TemporaryDirectory(prefix="owned-many-probe-") as build:
        shim = Path(build) / "wal.so"
        subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", "-std=c11", "-O2", "-shared", "-fPIC", str(source), "-o", str(shim)], check=True)
        record["probe_elf_sha256"] = sha(shim.read_bytes())
        for op in ["put", "delete"]:
            for phase in ["enospc-header", "enospc-partial", "eio-postsync", "kill-partial", "kill-postsync", "ack"]:
                with tempfile.TemporaryDirectory(prefix="owned-many-fault-", dir=a.data_root) as state:
                    case = check(binary, shim, Path(state).resolve(), op, phase)
                    record["cases"].append(case)
                    print(op, phase, case["before_reopen"], case["after_reopen"], flush=True)
    with a.output.open("x") as out:
        json.dump(record, out, indent=2)
        out.write("\n")


if __name__ == "__main__":
    main()
