#!/usr/bin/env python3
"""Run common distributed-state counterexamples on one CI worker, serially.

This reuses the first F round's exact-name, bounded-process oracle protocol.
Parent and candidate are built in the same absolute source/target directories.
All test files are identical; only candidate.patch changes production logic.
Expected failures require their specific assertion or deterministic schedule,
not merely a failing process. No timing is a performance measurement.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import time
import traceback

BASE = "4b416d3c74691510a3a2bec69d119de93d9d2979"
HERE = Path(__file__).resolve().parent


def utc():
    return datetime.now(timezone.utc).isoformat()


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def checked(command, *, cwd, env, log, timeout=1200):
    began = time.monotonic()
    receipt = dict(command=command, cwd=str(cwd), started_utc=utc(), timeout_seconds=timeout,
                   complete=False, log=log.name)
    record = log.with_name(log.name + ".receipt.json")
    write(record, receipt)
    child = None
    try:
        with log.open("w") as stream:
            child = subprocess.Popen(command, cwd=cwd, env=env, stdout=stream,
                                     stderr=subprocess.STDOUT, start_new_session=True)
            code = child.wait(timeout=timeout)
        receipt.update(exit_code=code, complete=True)
        if code:
            print(log.read_text(errors="replace")[-16000:], flush=True)
            raise RuntimeError(f"command exited {code}: {command}; see {log}")
    except BaseException as error:
        receipt["error"] = repr(error)
        if child is not None:
            try:
                os.killpg(child.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            child.wait()
            receipt["exit_code"] = child.returncode
        raise
    finally:
        receipt.update(ended_utc=utc(), seconds=time.monotonic()-began,
                       log_sha256=digest(log) if log.exists() else None)
        write(record, receipt)
    return receipt


def source(repo):
    paths = subprocess.check_output(["git", "ls-files", "-z", "src", "crates", "Cargo.toml", "Cargo.lock"],
                                    cwd=repo).decode().split("\0")
    selected = {repo / name for name in paths if name}
    for directory in (repo / "src", repo / "crates"):
        selected.update(directory.rglob("*.rs"))
    return {str(path.relative_to(repo)): digest(path)
            for path in sorted(selected) if path.is_file()}


def build(repo, out, env):
    out.mkdir()
    original = source(repo)
    command = ["cargo", "+1.100.0", "test", "-p", "nazo-state-server", "--lib",
               "--no-run", "--offline", "--locked", "--message-format=json-render-diagnostics"]
    before = utc()
    incomplete = dict(base=BASE, started_utc=before, clock_source="CI runner UTC",
                      source_sha256=original, complete=False, command=command,
                      rustc=subprocess.check_output(["rustc", "+1.100.0", "-Vv"], env=env, text=True),
                      environment={key: value for key, value in env.items()
                                   if key.startswith("CARGO_PROFILE_") or key in
                                   ("CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "CARGO_INCREMENTAL")})
    write(out / "manifest.json", incomplete)
    (out / "source.patch").write_bytes(subprocess.check_output(["git", "diff", "HEAD"], cwd=repo))
    result = checked(command, cwd=repo, env=env, log=out / "build.log")
    artifacts = []
    for line in (out / "build.log").read_text().splitlines():
        try:
            entry = json.loads(line)
        except ValueError:
            continue
        if entry.get("reason") == "compiler-artifact":
            artifacts.append(entry)
    matches = [item for item in artifacts if item.get("executable")
               and item.get("target", {}).get("name") == "nazo_state_server"
               and item.get("profile", {}).get("test") is True]
    if len(matches) != 1:
        raise RuntimeError(f"expected one service libtest, found {len(matches)}")
    selected = matches[0]
    binary = out / "libtest"
    shutil.copy2(selected["executable"], binary)
    receipt = dict(base=BASE, started_utc=before, ended_utc=utc(), clock_source="CI runner UTC",
                   source_sha256=original, source_unchanged=original == source(repo),
                   rustc=subprocess.check_output(["rustc", "+1.100.0", "-Vv"], env=env, text=True),
                   environment={key: value for key, value in env.items()
                                if key.startswith("CARGO_PROFILE_") or key in
                                ("CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "CARGO_INCREMENTAL")},
                   build=result, actual_artifacts=artifacts, selected_artifact=selected,
                   binary_sha256=digest(binary), binary=str(binary), complete=True,
                   performance_eligible=False)
    write(out / "manifest.json", receipt)
    if not receipt["source_unchanged"]:
        raise RuntimeError("source changed while building")
    return binary, receipt


def oracles(binary, definitions, variant, out):
    out.mkdir()
    if any(not row.get("parent_failure_markers") for row in definitions
           if not row["parent_expected_pass"]):
        raise RuntimeError("every expected parent failure needs a specific failure marker")
    listing = subprocess.run([str(binary), "--list"], capture_output=True, text=True,
                             check=True, timeout=30)
    (out / "test-list.txt").write_text(listing.stdout)
    known = {line.removesuffix(": test") for line in listing.stdout.splitlines()
             if line.endswith(": test")}
    expected = {row["test"] for row in definitions}
    if not expected <= known or len(expected) != len(definitions):
        raise RuntimeError(f"missing or duplicate exact test names: {sorted(expected-known)}")
    receipt = dict(variant=variant, binary_sha256=digest(binary), started_utc=utc(),
                   performance_eligible=False, complete=False, results=[])
    write(out / "results.json", receipt)
    for definition in definitions:
        name = definition["test"]
        command = [str(binary), name, "--exact", "--nocapture", "--test-threads=1"]
        began = time.monotonic()
        child = None
        log = ""
        process_error = None
        interrupted = None
        timed_out = False
        try:
            child = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                     text=True, errors="replace", start_new_session=True)
            log, _ = child.communicate(timeout=60)
        except BaseException as error:
            process_error = repr(error)
            if isinstance(error, (KeyboardInterrupt, SystemExit)):
                interrupted = error
            timed_out = isinstance(error, subprocess.TimeoutExpired)
            if child is not None:
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                log, _ = child.communicate()
            log += "\nORACLE_PROCESS_ERROR " + process_error + "\n"
        path = out / (name.replace("::", "__") + ".log")
        path.write_text(log)
        code = child.returncode if child is not None else None
        passed = code == 0 and process_error is None
        predicted = definition["parent_expected_pass"] if variant == "parent" else True
        markers = definition.get("parent_failure_markers", []) if not predicted else []
        marker_check = all(marker in log for marker in markers)
        matches = (process_error is None and passed == predicted and marker_check
                   and (passed or code == 101)
                   and "running 1 test" in log)
        row = dict(group=definition["group"], test=name, command=command,
                   exit_code=code, external_timeout=timed_out, process_error=process_error,
                   seconds=time.monotonic()-began, passed=passed,
                   expected_passed=predicted, required_failure_markers=markers,
                   failure_markers_present=marker_check, matches_expected=matches,
                   log=path.name, log_sha256=digest(path))
        receipt["results"].append(row)
        write(out / "results.json", receipt)
        print(json.dumps(row), flush=True)
        if not passed:
            print(log[-9000:], flush=True)
        if interrupted is not None:
            raise interrupted
    receipt.update(complete=True, ended_utc=utc(),
                   passed=sum(row["passed"] for row in receipt["results"]),
                   all_match_expected=all(row["matches_expected"] for row in receipt["results"]))
    write(out / "results.json", receipt)
    return receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--harness-repo", required=True, type=Path)
    parser.add_argument("--root", required=True, type=Path)
    args = parser.parse_args()
    def terminate(signum, _frame):
        raise KeyboardInterrupt(f"received signal {signum}")
    signal.signal(signal.SIGTERM, terminate)
    harness = args.harness_repo.resolve()
    root = args.root.resolve()
    root.mkdir(parents=True, exist_ok=False)
    out = root / "evidence"
    out.mkdir()
    repo = root / "source"
    target = root / "target"
    bundle = HERE / "sentinel_incarnation"
    definitions = json.loads((bundle / "expected.json").read_text())["tests"]
    env = os.environ.copy()
    for key in list(env):
        if key.startswith("CARGO_PROFILE_") or key in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS",
                                                       "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"):
            env.pop(key)
    env.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0",
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0", CARGO_TERM_COLOR="never")
    receipt = dict(base=BASE, started_utc=utc(), clock_source="CI runner UTC",
                   harness_head=subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=harness, text=True).strip(),
                   harness_files={str(path.relative_to(HERE)): digest(path)
                                  for path in sorted(HERE.rglob("*")) if path.is_file()},
                   affinity=sorted(os.sched_getaffinity(0)),
                   boot_id=Path("/proc/sys/kernel/random/boot_id").read_text().strip(),
                   complete=False, performance_eligible=False)
    write(out / "run.json", receipt)
    try:
        checked(["git", "clone", "--shared", "--no-checkout", str(harness), str(repo)],
                cwd=root, env=env, log=out / "clone.log", timeout=120)
        checked(["git", "checkout", "--detach", BASE], cwd=repo, env=env,
                log=out / "checkout.log", timeout=120)
        checked(["cargo", "+1.100.0", "fetch", "--locked"], cwd=repo, env=env,
                log=out / "fetch.log", timeout=600)
        checked(["git", "apply", "--check", str(bundle / "common.patch")], cwd=repo,
                env=env, log=out / "common-check.log", timeout=30)
        checked(["git", "apply", str(bundle / "common.patch")], cwd=repo,
                env=env, log=out / "common-apply.log", timeout=30)
        shutil.copy2(bundle / "common.patch", out / "common.patch")
        common_tests = {name: digest(repo / name) for name in
                        json.loads((bundle / "expected.json").read_text())["test_files"]}
        parent, parent_build = build(repo, out / "parent-build", env)
        receipt["parent"] = oracles(parent, definitions, "parent", out / "parent")
        checked(["git", "apply", "--check", str(bundle / "candidate.patch")], cwd=repo,
                env=env, log=out / "candidate-check.log", timeout=30)
        checked(["git", "apply", str(bundle / "candidate.patch")], cwd=repo,
                env=env, log=out / "candidate-apply.log", timeout=30)
        shutil.copy2(bundle / "candidate.patch", out / "candidate.patch")
        receipt["common_test_sha256"] = common_tests
        receipt["common_tests_identical"] = all(digest(repo / name) == value
                                                 for name, value in common_tests.items())
        if not receipt["common_tests_identical"]:
            raise RuntimeError("candidate altered a common test file")
        candidate, candidate_build = build(repo, out / "candidate-build", env)
        receipt["candidate"] = oracles(candidate, definitions, "candidate", out / "candidate")
        receipt["full_library"] = checked([str(candidate), "--nocapture", "--test-threads=1"],
                                           cwd=repo, env=env, log=out / "candidate-all-lib.log", timeout=180)
        print((out / "candidate-all-lib.log").read_text()[-6000:], flush=True)
        receipt["final_source_unchanged"] = candidate_build["source_sha256"] == source(repo)
        receipt["complete"] = True
        receipt["passed"] = (receipt["parent"]["all_match_expected"]
                             and receipt["candidate"]["all_match_expected"]
                             and receipt["final_source_unchanged"])
        if not receipt["passed"]:
            raise RuntimeError("one or more exact common oracle outcomes were unexpected")
    except BaseException as error:
        receipt["failure"] = dict(error=repr(error), traceback=traceback.format_exc())
        raise
    finally:
        receipt["ended_utc"] = utc()
        write(out / "run.json", receipt)
        print(json.dumps({key: receipt.get(key) for key in
                          ("base", "harness_head", "complete", "passed", "failure")}), flush=True)


if __name__ == "__main__":
    main()
