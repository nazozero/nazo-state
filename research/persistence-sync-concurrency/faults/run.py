#!/usr/bin/env python3
"""Run finite Linux syscall fault schedules against the public-API test helper.

The EIO injection is synthetic, including a failure after a successful real
fdatasync. No media-fault, actual kernel errseq or physical power-loss claim is
made. Never preload this controller into a performance run.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time


CASES = {
    "error-race": "FIRST_SYNTHETIC_EIO_RETURN",
    "reverse": "FIRST_SUCCESS_RETURN",
    "write-short": "INJECT_WRITE_SHORT",
    "write-eintr": "INJECT_WRITE_EINTR",
    "write-zero": "INJECT_WRITE_ZERO",
    "write-eio": "INJECT_WRITE_EIO",
    "sync-eio": "INJECT_SYNC_EIO_AFTER_REAL_SUCCESS",
    "cp-temp-write": "INJECT_CP_TEMP_WRITE_EIO",
    "cp-temp-sync": "INJECT_CP_TEMP_SYNC_EIO",
    "cp-rename": "INJECT_CP_RENAME_EIO",
    "cp-dir-sync": "INJECT_CP_DIRECTORY_SYNC_EIO",
    "cp-dup": "INJECT_SYNC_HANDLE_EMFILE",
    "open-dup": "INJECT_SYNC_HANDLE_EMFILE",
}


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read(path):
    return path.read_text(errors="replace") if path.exists() else ""


def wait_for(process, path, text, timeout=15):
    deadline = time.monotonic() + timeout
    while text not in read(path):
        if process.poll() is not None:
            raise RuntimeError(f"child exited before {text}")
        if time.monotonic() >= deadline:
            raise RuntimeError(f"timed out before {text}")
        time.sleep(0.002)


def run_case(executable, library, directory, mode):
    directory.mkdir(parents=True, exist_ok=False)
    stdout_path, stderr_path = directory / "stdout.log", directory / "stderr.log"
    events_path = directory / "events.log"
    command = [str(executable), "--ignored", "--exact", "fault_actor", "--nocapture",
               "--test-threads=1", "--format=terse"]
    environment = os.environ.copy()
    environment.update(LD_PRELOAD=str(library), NAZO_FAULT_ROOT=str(directory), NAZO_FAULT_MODE=mode)
    result = {"mode": mode, "command": command, "passed": False}
    with stdout_path.open("w") as stdout, stderr_path.open("w") as stderr:
        process = subprocess.Popen(command, env=environment, stdin=subprocess.DEVNULL,
                                   stdout=stdout, stderr=stderr)
        try:
            if mode in ("error-race", "reverse"):
                wait_for(process, events_path, "SECOND_REAL_SYNC_SUCCESS_RETURN")
                # The first syscall is still held after its real sync. Give the
                # second caller a bounded opportunity to reveal an early ACK.
                hold_started = time.monotonic()
                while time.monotonic() - hold_started < 0.250:
                    if "RESULT A OK" in read(stdout_path) or "RESULT B OK" in read(stdout_path):
                        raise RuntimeError("ACK escaped while another epoch sync result was unclassified")
                    if process.poll() is not None:
                        raise RuntimeError("child exited while first sync result was held")
                    time.sleep(0.002)
                result["no_ack_while_first_result_held_seconds"] = time.monotonic() - hold_started
                (directory / "release-first").write_text("release\n")
            code = process.wait(timeout=45)
            result["exit_code"] = code
            events, output = read(events_path), read(stdout_path)
            if code != 0:
                raise RuntimeError(f"public API fault helper failed with exit {code}")
            if CASES[mode] not in events:
                raise RuntimeError("required syscall fault/control was not reached")
            if "NS_EVENT FAULT_PASS" not in output:
                raise RuntimeError("missing complete public API recovery result")
            if mode == "error-race" and ("RESULT A OK" in output or "RESULT B OK" in output):
                raise RuntimeError("an operation acknowledged in a failed epoch")
            if mode not in ("reverse", "write-short", "write-eintr", "open-dup") and "FAILSTOP_PASS" not in output:
                raise RuntimeError("missing all-API failure check")
            if mode == "open-dup" and "OPEN_DUP_PASS" not in output:
                raise RuntimeError("missing failed-open lock release and durable reopen check")
            if mode in ("error-race", "reverse"):
                first_return = CASES[mode]
                if events.index("SECOND_REAL_SYNC_SUCCESS_RETURN") > events.index(first_return):
                    raise RuntimeError("the intended reverse completion schedule did not occur")
            result["passed"] = True
        except Exception as error:
            result["error"] = str(error)
        finally:
            if process.poll() is None:
                result["killed_by_controller"] = True
                process.kill()
            result["helper_final_exit_code"] = process.wait(timeout=10)
    result["stdout"] = read(stdout_path)
    result["stderr"] = read(stderr_path)
    result["events"] = read(events_path).splitlines()
    for name in ("stdout.log", "stderr.log", "events.log"):
        path = directory / name
        if path.exists(): result.setdefault("sha256", {})[name] = sha(path)
    (directory / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--executable", type=Path, required=True,
                        help="already-built concurrent_durability integration-test ELF")
    parser.add_argument("--helper-source-root", type=Path,
                        default=Path(__file__).resolve().parents[3],
                        help="actual helper source checkout; specify the negative checkout for a negative ELF")
    parser.add_argument("--output", type=Path, required=True, help="new output directory; refuses overwrite")
    parser.add_argument("--cc", default="cc")
    parser.add_argument("--case", action="append", choices=tuple(CASES))
    args = parser.parse_args()
    if sys.platform != "linux": parser.error("requires Linux syscall and /proc interfaces")
    executable, output = args.executable.resolve(), args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    root = args.helper_source_root.resolve()
    source = Path(__file__).with_name("interpose.c")
    library = output / "interpose.so"
    command = [args.cc, "-shared", "-fPIC", "-std=c11", "-Wall", "-Wextra", "-Werror",
               "-pthread", str(source), "-o", str(library)]
    compiled = subprocess.run(command, text=True, capture_output=True, timeout=60)
    receipt = {
        "claim": "synthetic syscall failures, gated return ordering, public API fail-stop and reopen; not physical power loss or actual kernel errseq injection",
        "helper_elf_sha256": sha(executable),
        "helper_source_root": str(root),
        "compiled_sources_sha256": {name: sha(root / name) for name in
                                    ["tests/concurrent_durability.rs", "src/commit.rs",
                                     "src/journal.rs", "src/durable.rs", "src/lib.rs",
                                     "src/store.rs", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml"]},
        "controller_sources_sha256": {"interpose.c": sha(source), "run.py": sha(Path(__file__))},
        "compile": {"command": command, "exit_code": compiled.returncode,
                    "stdout": compiled.stdout, "stderr": compiled.stderr},
        "cases": [],
    }
    if compiled.returncode == 0:
        receipt["interposer_sha256"] = sha(library)
        for mode in args.case or CASES:
            result = run_case(executable, library, output / "cases" / mode, mode)
            receipt["cases"].append(result)
            print(json.dumps({"mode": mode, "passed": result["passed"], "error": result.get("error")}), flush=True)
    receipt["passed"] = compiled.returncode == 0 and bool(receipt["cases"]) and all(case["passed"] for case in receipt["cases"])
    (output / "receipt.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"passed": receipt["passed"], "receipt": str(output / "receipt.json")}), flush=True)
    return 0 if receipt["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
