#!/usr/bin/env python3
"""Build and run the independent candidate and early-ACK negative controls.

Every compile/test phase holds the project's cooperative timing lock. Original
failed commands and results are retained. No source edit is made to the candidate.
"""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def manifest(source):
    names = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "tests/concurrent_durability.rs"]
    names.extend(str(path.relative_to(source)) for path in sorted((source / "src").glob("*.rs")))
    return {name: digest(source / name) for name in names}


def command_receipt(command, cwd, folder, name, lock, env=None, timeout=300):
    with lock.open("a") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        started = time.time_ns()
        process = subprocess.run(command, cwd=cwd, env=env, text=True, capture_output=True, timeout=timeout)
        ended = time.time_ns()
    (folder / f"{name}.stdout").write_text(process.stdout)
    (folder / f"{name}.stderr").write_text(process.stderr)
    receipt = {"argv": list(map(str, command)), "cwd": str(cwd), "started_utc_ns": started,
               "ended_utc_ns": ended, "exit_code": process.returncode,
               "stdout_sha256": digest(folder / f"{name}.stdout"),
               "stderr_sha256": digest(folder / f"{name}.stderr")}
    (folder / f"{name}.json").write_text(json.dumps(receipt, indent=2) + "\n")
    return process, receipt


def build(source, target, output, label, args):
    before = manifest(source)
    command = [str(args.cargo), "+1.100.0", "test", "--locked", "--offline", "--all-features",
               "--test", "concurrent_durability", "--no-run", "--message-format=json",
               "--target-dir", str(target), "-j4"]
    process, receipt = command_receipt(command, source, output, f"{label}-build", args.lock)
    if process.returncode:
        raise RuntimeError(f"{label} build failed; original build logs retained")
    after = manifest(source)
    if before != after:
        raise RuntimeError(f"{label} source changed while building")
    executable = None
    for line in process.stdout.splitlines():
        row = json.loads(line)
        if row.get("reason") == "compiler-artifact" and row.get("executable"):
            executable = Path(row["executable"])
    if executable is None:
        raise RuntimeError(f"{label} helper ELF not found")
    receipt.update(source_sha256=after, executable=str(executable), executable_sha256=digest(executable))
    (output / f"{label}-identity.json").write_text(json.dumps(receipt, indent=2) + "\n")
    return executable, receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, default=Path(__file__).resolve().parents[3])
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--build-root", type=Path,
                        help="temporary negative checkout/build location outside evidence; defaults beside the source checkout")
    parser.add_argument("--cargo", type=Path, default=Path(shutil.which("cargo") or Path.home() / ".cargo/bin/cargo"))
    parser.add_argument("--lock", type=Path, default=Path("/tmp/nazo-state-round5-timing.lock"))
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    build_root = (args.build_root or source.parent / "fault-validation-builds" / output.name).resolve()
    output.mkdir(parents=True, exist_ok=False)
    receipt = {"passed": False, "scope": "five concurrent ACK/SIGKILL cohorts and thirteen synthetic syscall scenarios, plus an early-ACK negative source control"}
    try:
        compiler = subprocess.run([str(args.cargo.with_name("rustc")), "+1.100.0", "-Vv"], text=True, capture_output=True, check=True)
        receipt["rustc"] = compiler.stdout
        if "release: 1.100.0\n" not in compiler.stdout:
            raise RuntimeError("exact Rust 1.100.0 required")
        executable, receipt["candidate"] = build(source, source / "target", output, "candidate", args)
        environment = os.environ.copy()
        environment["NAZO_TEST_DIRECTORY"] = str(output / "crash-wal-temporary")
        environment["NAZO_CONCURRENT_EVIDENCE"] = str(output / "crash-ledgers")
        command = [str(executable), "--exact", "concurrent_acknowledgements_preserve_atomic_witnesses_and_dependencies", "--nocapture", "--test-threads=1"]
        process, receipt["crash"] = command_receipt(command, source, output, "candidate-crash", args.lock, env=environment)
        if process.returncode:
            raise RuntimeError("candidate concurrent crash oracle failed")
        command = ["python3", str(source / "research/persistence-sync-concurrency/faults/verify_crash.py"),
                   str(output / "crash-ledgers")]
        process, receipt["independent_crash_oracle"] = command_receipt(command, source, output, "independent-crash-oracle", args.lock)
        if process.returncode:
            raise RuntimeError("independent Python crash oracle failed")
        command = ["python3", str(source / "research/persistence-sync-concurrency/faults/run.py"),
                   "--executable", str(executable), "--output", str(output / "positive-faults")]
        process, receipt["faults"] = command_receipt(command, source, output, "candidate-faults", args.lock)
        if process.returncode:
            raise RuntimeError("candidate fault oracle failed")
        negative = build_root / "negative-source"
        (negative / "src").mkdir(parents=True)
        (negative / "tests").mkdir()
        for name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml"):
            shutil.copy2(source / name, negative / name)
        for path in (source / "src").glob("*.rs"):
            shutil.copy2(path, negative / "src" / path.name)
        shutil.copy2(source / "tests/concurrent_durability.rs", negative / "tests/concurrent_durability.rs")
        path = negative / "src/commit.rs"
        text = path.read_text()
        original = "if state.active == 0 && !self.owner.is_failed() {"
        changed = "if !self.owner.is_failed() {"
        if text.count(original) != 1:
            raise RuntimeError("negative control's precise target is absent or ambiguous")
        path.write_text(text.replace(original, changed))
        (output / "negative-control.patch").write_text(
            "--- candidate/src/commit.rs\n+++ negative/src/commit.rs\n@@\n-" + original + "\n+" + changed + "\n")
        negative_elf, receipt["negative"] = build(negative, build_root / "negative-target", output, "negative", args)
        command = ["python3", str(source / "research/persistence-sync-concurrency/faults/run.py"),
                   "--executable", str(negative_elf), "--output", str(output / "negative-faults"), "--case", "error-race"]
        command.extend(["--helper-source-root", str(negative)])
        process, receipt["negative_execution"] = command_receipt(command, source, output, "negative-oracle", args.lock)
        negative_result = json.loads((output / "negative-faults/receipt.json").read_text())
        case = negative_result["cases"][0]
        if process.returncode == 0 or case.get("error") != "ACK escaped while another epoch sync result was unclassified":
            raise RuntimeError("negative control was not rejected by the intended early-ACK assertion")
        receipt["negative_rejected_by_early_ack_oracle"] = True
        receipt["passed"] = True
    except Exception as error:
        receipt["error"] = str(error)
    (output / "validation.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"passed": receipt["passed"], "error": receipt.get("error"), "receipt": str(output / "validation.json")}), flush=True)
    return 0 if receipt["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
