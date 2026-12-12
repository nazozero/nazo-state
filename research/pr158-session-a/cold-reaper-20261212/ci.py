#!/usr/bin/env python3
"""Frozen, std-only native-platform gate; no Cargo build or artifact upload."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import signal
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[3]
SOURCES = {
    "crates/nazo-state-server/src/reaper.rs": "33500c8ce4829343114042451b49723e22278687a99d099c771b247aa56990fd",
    "crates/nazo-state-server/src/reaper/tests.rs": "e2d72ab57761773ad23dd56cf027664bf8ffe52fae5ebdd262653f8a7bb05ece",
}
CASES = sorted("reaper::tests::" + name for name in (
    "a_pending_weak_owner_is_released_before_the_worker_sleeps",
    "callback_panic_closes_scheduling_and_retains_payload_until_terminal_join",
    "concurrent_terminal_joins_wait_for_the_real_tls_lease",
    "last_owner_and_original_payload_drop_only_after_terminal_join_publication",
    "notifications_during_a_callback_survive_its_idle_result_and_coalesce",
    "payload_drop_reenters_published_failure_and_panics_without_stranding_joiners",
    "pending_rechecks_without_any_service_poll_or_further_notification",
    "self_join_is_rejected_while_another_caller_owns_the_handle",
    "stop_racing_os_spawn_retains_the_unpublished_handle_until_real_tls_join",
    "tls_destructor_rejects_self_join_while_an_external_join_owns_the_handle",
    "two_fixed_slots_receive_idle_notifications_on_one_unlocked_worker",
    "unused_registration_and_failed_activation_start_no_worker",
))


def emit(event, **fields):
    print(json.dumps(dict(event=event, **fields), sort_keys=True), flush=True)


def digest(path):
    with Path(path).open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def source_identity():
    for name, expected in SOURCES.items():
        actual = digest(ROOT / name)
        if actual != expected:
            raise RuntimeError(f"source SHA256 mismatch: {name}: {actual}")
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    expected_head = os.environ.get("GITHUB_SHA")
    if expected_head and expected_head != head:
        raise RuntimeError(f"checkout changed: expected {expected_head}, got {head}")
    if subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT):
        raise RuntimeError("source checkout is not clean")
    return head


def run(command, timeout, label):
    started = time.monotonic()
    env = os.environ.copy()
    env["RUST_BACKTRACE"] = "0"
    options = {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP} if os.name == "nt" else {"start_new_session": True}
    process = subprocess.Popen(command, cwd=ROOT, env=env, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT, text=True, **options)
    expired = False
    try:
        output, _ = process.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        expired = True
        if os.name == "nt":
            subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=10)
            if process.poll() is None:
                process.kill()
        else:
            os.killpg(process.pid, signal.SIGKILL)
        output, _ = process.communicate(timeout=10)
    emit("process", label=label, exit=process.returncode, timed_out=expired,
         seconds=round(time.monotonic() - started, 3), timeout_seconds=timeout)
    if process.returncode or expired:
        print(output[-12000:], flush=True)
    return process.returncode, expired, output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--verify-only", action="store_true")
    args = parser.parse_args()
    head = source_identity()
    emit("source", head=head, sources=SOURCES, cases=CASES,
         system=platform.system(), machine=platform.machine())
    if args.verify_only:
        emit("static-only", executed_tests=0)
        return 0
    tool = ["rustup", "run", "1.100.0", "rustc"]
    code, expired, version = run([*tool, "--version"], 30, "rustc-version")
    if code or expired or not version.startswith("rustc 1.100.0 "):
        raise RuntimeError(f"unexpected toolchain: {version[:400]}")
    emit("toolchain", rustc=version.strip(), profile="O0/debug0 std-only correctness")
    with tempfile.TemporaryDirectory(prefix="nazo-reaper-ci-", dir=os.environ.get("RUNNER_TEMP")) as directory:
        binary = Path(directory) / ("reaper-tests.exe" if os.name == "nt" else "reaper-tests")
        harness = ROOT / "research/pr158-session-a/cold-reaper-20261212/ci.rs"
        command = [*tool, "--edition=2024", "--test", "--crate-name", "cold_reaper_ci",
                   "-C", "opt-level=0", "-C", "debuginfo=0", str(harness), "-o", str(binary)]
        emit("build-command", command=command)
        code, expired, _ = run(command, 180, "build")
        if code or expired:
            return 1
        binary_hash = digest(binary)
        emit("binary", sha256=binary_hash, bytes=binary.stat().st_size)
        code, expired, output = run([str(binary), "--list", "--format=terse"], 30, "enumeration")
        cases = sorted(line[:-6] for line in output.splitlines() if line.endswith(": test"))
        if code or expired or cases != CASES:
            raise RuntimeError(f"exact test set mismatch: {cases}")
        passed = 0
        for case in CASES:
            if digest(binary) != binary_hash:
                raise RuntimeError("test executable changed")
            code, expired, output = run([str(binary), case, "--exact", "--nocapture", "--test-threads=1"], 30, case)
            summary = "test result: ok. 1 passed; 0 failed; 0 ignored;"
            ok = code == 0 and not expired and summary in output
            passed += ok
            emit("case", name=case, passed=ok, binary_sha256=binary_hash)
            if not ok and not code and not expired:
                print(output[-12000:], flush=True)
        if source_identity() != head or digest(binary) != binary_hash:
            raise RuntimeError("source or executable changed during the gate")
        emit("result", head=head, passed=passed, total=len(CASES), binary_sha256=binary_hash)
        return 0 if passed == len(CASES) else 1


if __name__ == "__main__":
    raise SystemExit(main())
