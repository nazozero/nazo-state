#!/usr/bin/env python3
"""Record the final CI correctness gates, one cooperative timing lock at a time.

Source-manifest freeze/check intentionally belongs to the final packaging step.
This controller never retries a gate and never edits the compiled input files.
"""

import datetime
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[2]
OUTPUT = ROOT / "research/persistence-sync-concurrency/evidence/final-correctness-v1"
LOCK = Path("/tmp/nazo-state-round5-timing.lock")
CARGO = shutil.which("cargo") or str(Path.home() / ".cargo/bin/cargo")
TOOLCHAIN = "+1.100.0"
SUMMARY_RE = re.compile(
    r"^test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored; "
    r"(\d+) measured; (\d+) filtered out; finished in (.+)$", re.MULTILINE
)


def utc():
    return datetime.datetime.now(datetime.timezone.utc).isoformat()


def sha(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def source_identity():
    paths = set()
    for pattern in ("Cargo.toml", "Cargo.lock", "rust-toolchain*", "build.rs",
                    ".cargo/config*", "src/**/*.rs", "tests/**/*.rs",
                    "acceptance/*.py", "acceptance/Cargo.*", "acceptance/*/*.rs",
                    "tools/acceptance/*.py", "tools/acceptance/*.c",
                    ".github/workflows/*.yml"):
        paths.update(path for path in ROOT.glob(pattern) if path.is_file())
    return {str(path.relative_to(ROOT)): sha(path) for path in sorted(paths)}


def summary_counts(stdout, stderr):
    suites = []
    names = re.findall(r"^\s*Running (.+?) \([^\n]+\)$", stderr, re.MULTILINE)
    doctests = re.findall(r"^\s*Doc-tests ([^\n]+)$", stderr, re.MULTILINE)
    for index, match in enumerate(SUMMARY_RE.finditer(stdout)):
        status, passed, failed, ignored, measured, filtered, duration = match.groups()
        entry = dict(index=index, status=status, passed=int(passed), failed=int(failed),
                     ignored=int(ignored), measured=int(measured),
                     filtered_out=int(filtered), reported_duration=duration)
        if index < len(names):
            entry.update(suite=names[index], doctest=False)
        elif len(doctests) == 1:
            # Rust 1.100 emits separate executable and compile-fail doctest
            # summaries after a single Doc-tests header. Both are doctests.
            entry.update(suite=doctests[0], doctest=True,
                         doctest_group=index - len(names) + 1)
        elif not names and not doctests:
            entry.update(suite="standalone test executable", doctest=False)
        suites.append(entry)
    result = {"rust_suites": suites,
              "classification_complete": all("doctest" in suite for suite in suites),
              "regular_executable_count": len(names), "doctest_header_count": len(doctests)}
    if suites:
        for label, subset in (("regular", [s for s in suites if not s.get("doctest", False)]),
                              ("doctests", [s for s in suites if s.get("doctest", False)])):
            result[label] = {key: sum(s[key] for s in subset)
                             for key in ("passed", "failed", "ignored", "measured", "filtered_out")}
    python = re.search(r"Ran (\d+) tests? in ([^\n]+)\n\n(OK(?: \([^\n]+\))?|FAILED[^\n]*)",
                       stderr)
    if python:
        result["python_unittest"] = {"ran": int(python[1]), "reported_duration": python[2],
                                     "result": python[3]}
    return result


def review():
    """Recount retained logs only; do not execute any build or correctness gate."""
    raw = json.loads((OUTPUT / "summary.json").read_text())
    initial = json.loads((OUTPUT / "source-identity.json").read_text())
    identity = json.loads((OUTPUT / "identity.json").read_text())
    snapshot = OUTPUT / "controller-invoked.py"
    assert sha(snapshot) == identity["controller_sha256"]
    result = {
        "reviewed_utc": utc(), "review_controller_sha256": sha(__file__),
        "invoked_controller_sha256": sha(snapshot), "raw_summary_sha256": sha(OUTPUT / "summary.json"),
        "claim": "offline recount of retained stdout/stderr; no gate was rerun",
        "correction": "The invoked controller treated the second Rust 1.100 doctest summary as regular. "
                      "Both executable and compile-fail doctest summaries are doctests. "
                      "Original logs, summary and command receipts are retained unchanged.",
        "source_manifest_check": "not run; deferred until final packaging",
        "compiled_inputs_unchanged": source_identity() == initial,
        "gates": [],
    }
    for gate in raw["gates"]:
        receipt_path = OUTPUT / gate["receipt"]
        receipt = json.loads(receipt_path.read_text())
        folder = receipt_path.parent
        for name, log in receipt["logs"].items():
            assert sha(folder / (name + ".log")) == log["sha256"], str(folder)
        stdout = (folder / "stdout.log").read_text()
        stderr = (folder / "stderr.log").read_text()
        counts = summary_counts(stdout, stderr)
        item = {key: receipt[key] for key in ("name", "argv", "started_utc", "ended_utc", "exit_code", "passed")}
        item.update(counts=counts, raw_receipt_sha256=sha(receipt_path),
                    logs=receipt["logs"], inputs_unchanged=receipt["source_before"] == receipt["source_after"] == initial,
                    ignored_tests=re.findall(r"^test (.+?) \.\.\. ignored(?:, (.+))?$", stdout, re.MULTILINE))
        if gate["name"] == "06-directory-sync":
            detail_path = OUTPUT / "directory-sync.json"
            assert sha(detail_path) == receipt["directory_sync"]["receipt_sha256"]
            detail = json.loads(detail_path.read_text())
            execution = detail["execution"]
            item["helper_counts"] = summary_counts(execution["stdout"], execution["stderr"])
            item["helper_passed"] = detail["passed"] and execution["code"] == 0
            item["parent_sync_events"] = execution["parent_sync_events"]
        result["gates"].append(item)
    result["passed"] = raw["complete"] and raw["passed"] and result["compiled_inputs_unchanged"] and all(
        item["passed"] and item["inputs_unchanged"] and item["counts"]["classification_complete"]
        for item in result["gates"])
    write_json(OUTPUT / "count-review.json", result)
    print(json.dumps({"passed": result["passed"], "gate_count": len(result["gates"]),
                      "receipt": str(OUTPUT / "count-review.json")}))
    return 0 if result["passed"] else 1


def executable_identity(stderr):
    results = {}
    for name in re.findall(r"^\s*Running .+? \(([^\n]+)\)$", stderr, re.MULTILINE):
        path = Path(name)
        if not path.is_absolute():
            path = ROOT / path
        results[name] = {"sha256": sha(path), "bytes": path.stat().st_size} if path.is_file() else {"missing": True}
    return results


def metadata(command, environment):
    result = subprocess.run(command, cwd=ROOT, env=environment, capture_output=True,
                            text=True, timeout=30)
    return {"command": command, "exit_code": result.returncode,
            "stdout": result.stdout, "stderr": result.stderr}


def main():
    OUTPUT.mkdir(parents=True, exist_ok=False)
    work = Path(tempfile.mkdtemp(prefix="nazo-final-correctness-", dir=ROOT.parent))
    tests = work / "test-directories"
    temporary = work / "temporary"
    tests.mkdir()
    temporary.mkdir()
    environment = os.environ.copy()
    dropped = sorted(name for name in environment if name.startswith("NAZO_") or name == "LD_PRELOAD")
    for name in dropped:
        environment.pop(name)
    overrides = {
        "PATH": str(Path(CARGO).parent) + os.pathsep + environment.get("PATH", ""),
        "NAZO_TEST_DIRECTORY": str(tests), "TMPDIR": str(temporary),
        "CARGO_NET_OFFLINE": "true", "CARGO_BUILD_JOBS": "4",
        "PYTHONDONTWRITEBYTECODE": "1", "CARGO_TERM_COLOR": "never",
    }
    environment.update(overrides)
    cargo = [CARGO, TOOLCHAIN]
    commands = [
        ("01-root-fmt", cargo + ["fmt", "--all", "--", "--check"]),
        ("02-root-clippy", cargo + ["clippy", "--all-targets", "--all-features", "--locked", "--", "-D", "warnings"]),
        ("03-root-no-default", cargo + ["test", "--no-default-features", "--locked"]),
        ("04-root-all-features-debug", cargo + ["test", "--all-features", "--locked"]),
        ("05-root-all-features-release", cargo + ["test", "--all-features", "--release", "--locked"]),
        ("06-directory-sync", [sys.executable, "tools/acceptance/check_directory_sync.py", "--output", str(OUTPUT / "directory-sync.json")]),
        ("07-acceptance-fmt", cargo + ["fmt", "--manifest-path", "acceptance/Cargo.toml", "--", "--check"]),
        ("08-acceptance-tests", cargo + ["test", "--manifest-path", "acceptance/Cargo.toml", "--locked"]),
        ("09-acceptance-clippy", cargo + ["clippy", "--manifest-path", "acceptance/Cargo.toml", "--all-targets", "--locked", "--", "-D", "warnings"]),
        ("10-acceptance-python", [sys.executable, "-m", "unittest", "discover", "-s", "acceptance", "-p", "test_*.py"]),
    ]
    baseline = source_identity()
    write_json(OUTPUT / "source-identity.json", baseline)
    identity = {
        "created_utc": utc(), "cwd": str(ROOT), "lock_path": str(LOCK),
        "controller_sha256": sha(__file__), "compiled_inputs": "source-identity.json",
        "source_manifest_check": "intentionally deferred until final documentation freeze",
        "environment_overrides": overrides, "removed_inherited_variables": dropped,
        "inherited_build_overrides": {name: environment[name] for name in
            ("RUSTFLAGS", "RUSTDOCFLAGS", "CARGO_TARGET_DIR", "RUSTC", "RUSTDOC", "RUSTC_WRAPPER",
             "RUSTC_WORKSPACE_WRAPPER", "CARGO_ENCODED_RUSTFLAGS", "CARGO_ENCODED_RUSTDOCFLAGS") if name in environment},
        "platform": platform.platform(), "temporary_root": str(work),
        "commands": [{"name": name, "argv": command} for name, command in commands],
    }
    with LOCK.open("a+") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            identity["tools"] = {name: metadata(command, environment) for name, command in (
                ("rustc", ["rustc", TOOLCHAIN, "--version", "--verbose"]),
                ("cargo", cargo + ["--version", "--verbose"]),
                ("rustfmt", ["rustfmt", TOOLCHAIN, "--version"]),
                ("clippy", cargo + ["clippy", "--version"]),
                ("python", [sys.executable, "-VV"]), ("cc", ["cc", "--version"]),
                ("git-head", ["git", "rev-parse", "HEAD"]),
                ("filesystem", ["findmnt", "--json", "-T", str(work), "-o", "TARGET,SOURCE,FSTYPE,OPTIONS"]),
            )}
        finally:
            fcntl.flock(lock, fcntl.LOCK_UN)
    write_json(OUTPUT / "identity.json", identity)
    receipts = []
    campaign = {"started_utc": utc(), "complete": False, "passed": False, "gates": receipts}
    write_json(OUTPUT / "summary.json", campaign)
    for name, command in commands:
        folder = OUTPUT / name
        folder.mkdir()
        receipt = {"name": name, "argv": command, "cwd": str(ROOT), "queued_utc": utc(),
                   "environment_overrides": overrides, "lock_path": str(LOCK)}
        print(json.dumps({"gate": name, "status": "waiting-for-lock", "at": utc()}), flush=True)
        with LOCK.open("a+") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            try:
                before = source_identity()
                receipt.update(started_utc=utc(), started_ns=time.time_ns(), source_before=before,
                               matches_initial_inputs=before == baseline)
                write_json(folder / "receipt.json", receipt)
                print(json.dumps({"gate": name, "status": "started", "at": receipt["started_utc"]}), flush=True)
                start = time.monotonic()
                with (folder / "stdout.log").open("wb") as stdout, (folder / "stderr.log").open("wb") as stderr:
                    process = subprocess.Popen(command, cwd=ROOT, env=environment, stdout=stdout,
                                               stderr=stderr, start_new_session=True)
                    receipt["pid"] = process.pid
                    try:
                        receipt["exit_code"] = process.wait(timeout=1200)
                    except subprocess.TimeoutExpired:
                        os.killpg(process.pid, signal.SIGKILL)
                        receipt["exit_code"] = process.wait()
                        receipt["timeout_seconds"] = 1200
                receipt.update(ended_utc=utc(), ended_ns=time.time_ns(), elapsed_seconds=time.monotonic() - start)
                stdout_text = (folder / "stdout.log").read_text(errors="replace")
                stderr_text = (folder / "stderr.log").read_text(errors="replace")
                after = source_identity()
                receipt.update(source_after=after, inputs_unchanged=before == after,
                               counts=summary_counts(stdout_text, stderr_text),
                               executed_elf=executable_identity(stderr_text))
                receipt["logs"] = {stream: {"path": str((folder / (stream + ".log")).relative_to(OUTPUT)),
                                             "sha256": sha(folder / (stream + ".log"))}
                                   for stream in ("stdout", "stderr")}
                if name == "06-directory-sync" and (OUTPUT / "directory-sync.json").exists():
                    detail = json.loads((OUTPUT / "directory-sync.json").read_text())
                    execution = detail.get("execution", {})
                    receipt["directory_sync"] = {"passed": detail.get("passed"),
                        "execution_exit_code": execution.get("code"), "elf_sha256": detail.get("elf_sha256"),
                        "counts": summary_counts(execution.get("stdout", ""), execution.get("stderr", "")),
                        "receipt_sha256": sha(OUTPUT / "directory-sync.json")}
                receipt["passed"] = receipt["exit_code"] == 0 and before == after == baseline
            finally:
                fcntl.flock(lock, fcntl.LOCK_UN)
        write_json(folder / "receipt.json", receipt)
        receipts.append({"name": name, "exit_code": receipt["exit_code"], "passed": receipt["passed"],
                         "counts": receipt["counts"], "receipt": str((folder / "receipt.json").relative_to(OUTPUT))})
        write_json(OUTPUT / "summary.json", campaign)
        print(json.dumps({"gate": name, "status": "passed" if receipt["passed"] else "FAILED",
                          "exit_code": receipt["exit_code"], "counts": receipt["counts"], "at": utc()}), flush=True)
        if not receipt["inputs_unchanged"] or not receipt["matches_initial_inputs"]:
            campaign["stopped_reason"] = "compiled inputs changed; no subsequent gate was attempted"
            break
    write_json(OUTPUT / "source-identity-after.json", source_identity())
    remaining = [{"path": str(path.relative_to(work)), "bytes": path.stat().st_size, "sha256": sha(path)}
                 for path in sorted(work.rglob("*")) if path.is_file()]
    write_json(OUTPUT / "temporary-retention.json", {"root": str(work), "remaining_files": remaining,
        "action": "removed empty owned temporary tree" if not remaining else "retained for inspection"})
    if not remaining:
        shutil.rmtree(work)
    campaign.update(ended_utc=utc(), complete=len(receipts) == len(commands),
                    passed=len(receipts) == len(commands) and all(r["passed"] for r in receipts))
    write_json(OUTPUT / "summary.json", campaign)
    print(json.dumps({"complete": campaign["complete"], "passed": campaign["passed"],
                      "receipt": str(OUTPUT / "summary.json")}), flush=True)
    return 0 if campaign["passed"] else 1


if __name__ == "__main__":
    if sys.argv[1:] == ["--review"]:
        sys.exit(review())
    if sys.argv[1:]:
        sys.exit("usage: correctness.py [--review]")
    sys.exit(main())
