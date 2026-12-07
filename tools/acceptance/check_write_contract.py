#!/usr/bin/env python3
"""Real Linux syscall faults plus explicit suffix/corruption recovery controls.

SIGKILL tests OS-page-cache survival, never power-loss persistence.
The copied-file controls describe constructed images, not physical crash rates.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import time


def run(binary, directory, phase, shim=None, expected=None, marker=None, worker="write_fault_worker"):
    env = dict(os.environ, NAZO_WRITE_DIR=str(directory), NAZO_WRITE_PHASE=phase)
    if expected is not None:
        env["NAZO_WRITE_EXPECT"] = str(expected)
    if shim:
        env["LD_PRELOAD"] = str(shim)
    args = [str(binary), "--exact", worker, "--ignored", "--nocapture", "--test-threads=1"]
    proc = subprocess.Popen(args, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    kill = phase.startswith("kill") or phase == "ack"
    if kill:
        boundary = directory / ("ack" if phase == "ack" else "events")
        deadline = time.monotonic() + 15
        # open(O_CREAT) precedes the worker's write. Only the complete marker
        # proves that the intended kernel boundary was reached.
        contents = b"2" if phase == "ack" else (marker + "\n").encode()
        while not boundary.is_file() or boundary.read_bytes() != contents:
            if proc.poll() is not None or time.monotonic() > deadline:
                proc.kill()
                raise AssertionError((phase, proc.communicate()[0]))
            time.sleep(.002)
        proc.kill()
    try:
        output = proc.communicate(timeout=20)[0]
    except subprocess.TimeoutExpired:
        proc.kill()
        raise AssertionError((phase, "worker timed out", proc.communicate()[0])) from None
    assert proc.returncode == (-signal.SIGKILL if kill else 0), (phase, proc.returncode, output)
    return output


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--test-binary", required=True, type=Path)
    p.add_argument("--data-root", type=Path, default=Path("/tmp"))
    p.add_argument("--output", required=True, type=Path)
    a = p.parse_args()
    binary = a.test_binary.resolve()
    source = Path(__file__).with_name("write_contract_probe.c")
    receipt = {"test_elf_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(), "cases": []}
    # Each boundary must actually fire. A successful short-write retry alone
    # would also succeed if the injector missed the syscall completely.
    phases = {
        "enospc": "header-fault", "eio": "header-fault", "zero": "header-fault",
        "partial-header": "short-header", "partial": "short-payload", "writeback-eio": "written-eio",
        "short-ok": "short-payload", "eintr-ok": "header-fault", "sync-eio": "sync-eio",
        "sync-post-eio": "sync-returned", "checkpoint-temp-eio": "temp-eio",
        "checkpoint-dir-eio": "directory-eio", "kill-header": "short-header",
        "kill-partial": "short-payload", "kill-written": "written", "ack": None,
        "kill-sync": "sync-returned", "kill-checkpoint-temp": "temp-synced",
        "kill-checkpoint-renamed": "renamed",
    }
    with tempfile.TemporaryDirectory(prefix="write-probe-") as build:
        shim = Path(build) / "write.so"
        subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", "-std=c11", "-shared", "-fPIC", "-O2", str(source), "-o", str(shim)], check=True)
        for phase, marker in phases.items():
            with tempfile.TemporaryDirectory(prefix="write-fault-", dir=a.data_root) as state:
                directory = Path(state)
                output = run(binary, directory, phase, shim, marker=marker)
                events = (directory / "events").read_text() if (directory / "events").exists() else ""
                assert events.splitlines() == ([marker] if marker else []), (phase, events)
                old = phase in ("enospc", "eio", "zero", "partial-header", "partial", "kill-header", "kill-partial")
                recovered = run(binary, directory, "reopen", expected=1 if old else 2)
                assert f"RECOVERED {1 if old else 2}" in recovered, (phase, recovered)
                poison_expected = not phase.startswith("kill") and phase not in ("ack", "short-ok", "eintr-ok")
                assert ("POISON" in output) == poison_expected, (phase, output)
                receipt["cases"].append({"phase": phase, "events": events.splitlines(), "recovered": 1 if old else 2,
                                         "passed": True, "poison_checked": "POISON" in output})
                print(phase, "passed", flush=True)
        for phase in ("barrier-single", "barrier-parallel"):
            with tempfile.TemporaryDirectory(prefix="write-barrier-", dir=a.data_root) as state:
                directory = Path(state)
                for name in ("checkpoint-gate", "barrier-gate"):
                    os.mkfifo(directory / name)
                output = run(binary, directory, phase, shim, worker="checkpoint_failure_fences_inflight_write_barrier")
                assert "1 passed;" in output, (phase, output)
                receipt["cases"].append({"phase": phase, "passed": True, "old_barrier_rejected": True,
                                         "published_root_reopened": True})
                print(phase, "passed", flush=True)
        # A simulated whole unsynced suffix loss must recover the saved synced
        # prefix. A complete bad-CRC frame must fail rather than silently rollback.
        with tempfile.TemporaryDirectory(prefix="write-image-", dir=a.data_root) as state:
            directory = Path(state)
            run(binary, directory, "short-ok", shim)
            suffix = (directory / "state.wal").read_bytes()
            shutil.copyfile(directory / "synced-prefix", directory / "state.wal")
            run(binary, directory, "reopen", expected=1)
            receipt["cases"].append({"phase": "constructed-whole-suffix-loss", "passed": True})
            damaged = bytearray(suffix)
            damaged[-1] ^= 1
            (directory / "state.wal").write_bytes(damaged)
            env = dict(os.environ, NAZO_WRITE_DIR=str(directory), NAZO_WRITE_PHASE="reopen", NAZO_WRITE_EXPECT="2")
            failed = subprocess.run([str(binary), "--exact", "write_fault_worker", "--ignored"], env=env, capture_output=True)
            assert failed.returncode != 0
            assert (directory / "state.wal").read_bytes() == damaged
            receipt["cases"].append({"phase": "constructed-complete-bad-crc-rejected", "passed": True})
    a.output.parent.mkdir(parents=True, exist_ok=True)
    a.output.write_text(json.dumps(receipt, indent=2) + "\n")


if __name__ == "__main__":
    main()
