#!/usr/bin/env python3
"""Run exact production-only worker regression controls in a private worktree.

This delivered source does nothing until explicitly invoked. It never treats
compilation failure, zero matched tests, timeout, signal exit or the intentional
worker panic alone as an expected regression. No benchmark is run.
"""

import argparse
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import sys
import time
import tomllib
import traceback


PROFILE = {
    "CARGO_INCREMENTAL": "0",
    "CARGO_PROFILE_DEV_OPT_LEVEL": "0",
    "CARGO_PROFILE_DEV_DEBUG": "1",
    "CARGO_PROFILE_DEV_LTO": "off",
    "CARGO_PROFILE_DEV_CODEGEN_UNITS": "128",
    "CARGO_PROFILE_TEST_OPT_LEVEL": "0",
    "CARGO_PROFILE_TEST_DEBUG": "1",
    "CARGO_PROFILE_TEST_LTO": "off",
    "CARGO_PROFILE_TEST_CODEGEN_UNITS": "128",
}


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def now():
    return datetime.now(timezone.utc).isoformat()


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def write_json(path, value):
    Path(path).write_text(json.dumps(value, indent=2) + "\n")


def git(repo, *arguments):
    return subprocess.check_output(["git", "-C", str(repo), *arguments], timeout=30)


def stop_group(process):
    """Terminate only the new session started for this owned child process."""
    try:
        os.killpg(process.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        pass
    finally:
        # Cargo may exit before a compiler grandchild. The owned process group
        # must be stopped before the caller restores a production source file.
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    process.wait(timeout=5)


def harness_summary(text, outcome):
    if outcome == "ok":
        pattern = r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured;"
    else:
        pattern = r"test result: FAILED\. 0 passed; 1 failed; 0 ignored; 0 measured;"
    return re.search(pattern, text) is not None


def classify_negative(case, result, protocol):
    require(not result["timed_out"], "timeout is inconclusive, never an expected red")
    require(result["exit_code"] == 101, f"expected libtest panic exit 101, got {result['exit_code']}")
    stdout = Path(result["stdout"]).read_text(errors="replace")
    stderr = Path(result["stderr"]).read_text(errors="replace")
    combined = stdout + "\n" + stderr
    test = case["test"]
    require(harness_summary(stdout, "failed"), "negative control did not run exactly one failed test")
    require(re.search(r"test " + re.escape(test) + r" \.\.\. FAILED", stdout), "wrong failed test identity")
    require(not re.search(r"\b(?:WouldBlock|TimedOut|Timeout)\b", combined),
            "a timeout/resource-wait error cannot establish the intended regression")
    # Rust versions may include the thread ID after the quoted test name.
    location = re.search(
        r"thread ['\"]" + re.escape(test) + r"['\"](?: \(\d+\))? panicked at "
        r"[^\n]*work_tests\.rs:(\d+):\d+:", stderr,
    )
    require(location is not None, "missing named test-thread panic source location")
    line = int(location.group(1))
    require(line in case["expected_panic_lines"], f"panic occurred at unrelated test-source line {line}")
    details = {"expected_failure": True, "test": test, "panic_line": line}
    if case["name"] == "worker_receiver_unwind":
        compact = re.sub(r"\s+", "", combined).replace(",)", ")")
        assertion = (
            "assertionfailed:executor.dispatch(&db,&waiters,next,"
            "Some(Permit::acquire(&waiters).unwrap()),3,completed.clone(),wake).is_err()"
        )
        require(assertion in compact, "missing exact second-dispatch is_err assertion")
        details["marker"] = "second dispatch unexpectedly succeeded while the injected worker was paused"
        details["intentional_worker_panic_is_not_the_oracle"] = True
    elif case["name"] == "reactor_dispatch_propagation":
        require("called `Result::unwrap()` on an `Err` value" in combined,
                "missing request helper unwrap failure")
        allowed = protocol["reactor_allowed_error_kinds_by_line"][str(line)]
        kinds = [kind for kind in allowed if re.search(r"\b" + kind + r"\b", combined)]
        require(kinds, "request helper did not fail with an allowed connection-closure ErrorKind")
        details.update(marker="existing reactor connection closed after failed Lua dispatch",
            allowed_error_kinds=allowed, observed_error_kinds=kinds,
            set_caller_backtrace_present=re.search(
                r"work_tests\.rs:" + str(protocol["reactor_set_call_line"]) + r":", stderr) is not None,
            coverage="old behavior fails in the first startup-failure branch; candidate pass covers both branches")
    else:
        raise RuntimeError("unknown negative control case")
    return details


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", type=Path, required=True, help="existing local clone containing the candidate commit")
    parser.add_argument("--protocol-dir", type=Path, default=Path(__file__).resolve().parent)
    parser.add_argument("--candidate", help="exact SHA; defaults to the protocol candidate; critical source hashes must match")
    parser.add_argument("--output", type=Path, required=True, help="new output directory; upload it even on failure")
    parser.add_argument("--work", type=Path, help="new private RUNNER_TEMP child")
    parser.add_argument("--toolchain-bin", type=Path, help="installed Rust/Cargo 1.100.0 bin directory")
    parser.add_argument("--build-timeout", type=float, default=1800)
    parser.add_argument("--test-timeout", type=float, default=45)
    args = parser.parse_args()
    require(sys.platform == "linux", "the declared connection-close oracle targets Linux CI")
    require(math.isfinite(args.build_timeout) and args.build_timeout > 0
            and math.isfinite(args.test_timeout) and args.test_timeout > 0,
            "timeouts must be finite and positive")
    protocol_dir = args.protocol_dir.resolve()
    protocol = json.loads((protocol_dir / "protocol.json").read_text())
    require(protocol["schema"] == "pr158.worker-negative-protocol.v1", "unexpected protocol schema")
    candidate = args.candidate or protocol["candidate_commit"]
    require(re.fullmatch(r"[0-9a-f]{40}", candidate), "candidate must be an exact complete SHA")
    repo = args.repository.resolve()
    require(git(repo, "rev-parse", candidate + "^{commit}").decode().strip() == candidate, "candidate commit is unavailable")
    temp = Path(os.environ["RUNNER_TEMP"]).resolve()
    work = (args.work or temp / "pr158-worker-negative").resolve()
    out = args.output.resolve()
    require(work.is_relative_to(temp) and work != temp, "workspace must be a private RUNNER_TEMP child")
    require(not work.exists() and not out.exists(), "workspace/output already exists; refusing to overwrite evidence")
    require(not out.is_relative_to(work) and not work.is_relative_to(out), "workspace and evidence must not overlap")
    require(not work.is_relative_to(repo) and not repo.is_relative_to(work), "workspace and source repository must not overlap")
    if args.toolchain_bin:
        toolchain = args.toolchain_bin.resolve()
    else:
        toolchain = Path(subprocess.check_output(
            ["rustup", "which", "--toolchain", "1.100.0", "rustc"], text=True, timeout=30).strip()).resolve().parent
    work.mkdir(parents=True)
    out.mkdir(parents=True)
    common = out / "common"
    common.mkdir()
    source, target = work / "source", work / "target"
    env = os.environ.copy()
    removed = []
    for key in list(env):
        if key == "CARGO" or key.startswith("CARGO_") or key.startswith("RUST"):
            removed.append(key)
            del env[key]
    env.update(PROFILE)
    env.update(CARGO_BUILD_JOBS=str(min(2, len(os.sched_getaffinity(0)))), CARGO_HOME=str(work / "cargo-home"),
        CARGO_TARGET_DIR=str(target), CARGO_TERM_COLOR="never", RUSTC=str(toolchain / "rustc"),
        RUSTDOC=str(toolchain / "rustdoc"), RUST_BACKTRACE="1", PYTHONDONTWRITEBYTECODE="1",
        PATH=str(toolchain) + os.pathsep + env.get("PATH", ""))
    manifest = {"schema": "pr158.worker-negative-run.v1", "status": "running", "started": now(),
        "candidate_commit": candidate, "protocol_candidate_commit": protocol["candidate_commit"],
        "workspace": str(work), "source_directory": str(source), "target_directory": str(target),
        "runner_sha256": sha(__file__), "protocol_sha256": sha(protocol_dir / "protocol.json"),
        "environment": {key: env[key] for key in env if key.startswith(("CARGO_", "RUST"))},
        "removed_environment_names": sorted(removed), "commands": [], "positive_results": [], "negative_results": [],
        "profile_scope": "O0 functional libtest profile, debug line tables, LTO off, CGU128; no performance claims",
        "test_isolation": "each exact test is a fresh process/session with an external deadline",
        "build_timeout_seconds": args.build_timeout, "test_timeout_seconds": args.test_timeout}

    def save():
        write_json(out / "manifest.json", manifest)

    def command(name, argv, cwd, timeout):
        folder = out / name
        folder.mkdir(parents=True, exist_ok=False)
        stdout, stderr = folder / "stdout", folder / "stderr"
        record = {"name": name, "argv": [str(arg) for arg in argv], "cwd": str(cwd),
            "started": now(), "timeout_seconds": timeout, "timed_out": False,
            "stdout": str(stdout), "stderr": str(stderr)}
        manifest["commands"].append(record)
        save()
        print(json.dumps({"stage": name, "utc": now()}), flush=True)
        process = None
        start = time.monotonic_ns()
        with stdout.open("wb") as output, stderr.open("wb") as error:
            try:
                process = subprocess.Popen(record["argv"], cwd=cwd, env=env,
                    stdout=output, stderr=error, start_new_session=True)
                record["pid"] = process.pid
                try:
                    process.wait(timeout=timeout)
                except subprocess.TimeoutExpired:
                    record["timed_out"] = True
                    stop_group(process)
                if process.returncode != 0:
                    stop_group(process)
                record["exit_code"] = process.returncode
            except BaseException as failure:
                record["error"] = repr(failure)
                if process is not None:
                    stop_group(process)
                    record["exit_code"] = process.returncode
                raise
            finally:
                record.update(finished=now(), wall_ns=time.monotonic_ns() - start)
                output.flush()
                error.flush()
                record.update(stdout_sha256=sha(stdout), stderr_sha256=sha(stderr))
                write_json(folder / "command.json", record)
                save()
        return record

    def checked(name, argv, cwd, timeout=120):
        result = command(name, argv, cwd, timeout)
        require(not result["timed_out"] and result["exit_code"] == 0,
                f"{name} failed or timed out; this is not an expected negative-test result")
        return result

    def snapshot(name, changed_case=None):
        hashes = {path: sha(source / path) for path in protocol["files"]}
        for path, expected in protocol["files"].items():
            desired = changed_case["negative_sha256"] if changed_case and path == changed_case["production_path"] else expected["sha256"]
            require(hashes[path] == desired, f"unexpected source bytes in {path}")
        for hook in protocol["protected_hooks"]:
            require((source / hook["file"]).read_text().count(hook["text"]) == 1, "test hook was changed or removed")
        names = git(source, "diff", "--name-only", "HEAD").decode().splitlines()
        require(names == ([changed_case["production_path"]] if changed_case else []), "unexpected production/test diff")
        require(not git(source, "ls-files", "--others", "--exclude-standard"), "unexpected untracked source files")
        diff = git(source, "diff", "--binary", "HEAD")
        folder = out / "sources" / name
        folder.mkdir(parents=True, exist_ok=False)
        (folder / "source.diff").write_bytes(diff)
        result = {"commit": git(source, "rev-parse", "HEAD").decode().strip(),
            "tree": git(source, "rev-parse", "HEAD^{tree}").decode().strip(), "file_sha256": hashes,
            "test_source_unchanged": hashes[protocol["test_source"]] == protocol["files"][protocol["test_source"]]["sha256"],
            "protected_hooks_unchanged": True, "changed_paths": names,
            "diff_sha256": hashlib.sha256(diff).hexdigest()}
        write_json(folder / "identity.json", result)
        return result

    def build(name, changed_case=None):
        before = snapshot(name + "-before-build", changed_case)
        result = checked(name + "/build", [str(toolchain / "cargo"), "test", "--locked", "--profile", "test",
            "--no-run", "--all-features", "-p", "nazo-state-server", "--lib", "--message-format=json-render-diagnostics"],
            source, args.build_timeout)
        rows = [json.loads(line) for line in Path(result["stdout"]).read_text().splitlines() if line.strip()]
        require(any(row.get("reason") == "build-finished" and row.get("success") is True for row in rows),
                "no successful build-finished record; compilation errors never count as negative success")
        artifacts = [row for row in rows if row.get("reason") == "compiler-artifact"]
        found = [row for row in artifacts if row["target"]["name"] == "nazo_state_server"
            and row["target"]["kind"] == ["lib"] and row["profile"]["test"] and row.get("executable")]
        require(len(found) == 1, f"expected one server libtest executable, found {len(found)}")
        artifact = found[0]
        require(str(artifact["profile"]["opt_level"]) == "0", "expected explicit O0 functional profile")
        declared = set(tomllib.loads((source / "crates/nazo-state-server/Cargo.toml").read_text())["features"])
        require(declared <= set(artifact["features"]), "all declared server features were not enabled")
        executable = Path(artifact["executable"])
        with executable.open("rb") as stream:
            require(stream.read(4) == b"\x7fELF", "libtest executable is not ELF")
        identity = {"path": str(executable), "sha256": sha(executable), "bytes": executable.stat().st_size,
            "artifact": artifact, "source": before}
        after = snapshot(name + "-after-build", changed_case)
        require(before == after, "source changed during compilation")
        write_json(out / name / "build-artifacts.json", artifacts)
        write_json(out / name / "test-binary.json", identity)
        return identity

    def execute(name, identity, test):
        require(sha(identity["path"]) == identity["sha256"], "test ELF changed before execution")
        result = command(name, [identity["path"], test, "--exact", "--nocapture", "--test-threads=1", "--color", "never"],
            source, args.test_timeout)
        require(sha(identity["path"]) == identity["sha256"], "test ELF changed during execution")
        return result

    def interrupted(signum, _frame):
        raise KeyboardInterrupt(f"received signal {signum}")

    signal.signal(signal.SIGTERM, interrupted)
    try:
        save()
        shutil.copyfile(protocol_dir / "protocol.json", common / "protocol.json")
        shutil.copyfile(__file__, common / "run_worker_negative.py")
        for case in protocol["cases"]:
            require(sha(protocol_dir / case["patch"]) == case["patch_sha256"], "negative patch hash changed")
            shutil.copyfile(protocol_dir / case["patch"], common / case["patch"])
        manifest["common_files"] = {path.name: sha(path) for path in common.iterdir()}
        rustc = subprocess.check_output([str(toolchain / "rustc"), "-Vv"], text=True, env=env, timeout=30)
        cargo = subprocess.check_output([str(toolchain / "cargo"), "-V"], text=True, env=env, timeout=30)
        require("release: 1.100.0\n" in rustc and cargo.startswith("cargo 1.100.0 "), "Rust/Cargo 1.100.0 is required")
        manifest.update(rustc=rustc, cargo=cargo)
        # Reuse the already verified object database. A second local clone can
        # omit a requested commit's tree when the input checkout is shallow.
        checked("worktree-add", ["git", "worktree", "add", "--detach", "--no-checkout", str(source), candidate], repo)
        checked("checkout", ["git", "checkout", "--detach", "--force", candidate], source)
        baseline = build("candidate")
        for case in protocol["cases"]:
            result = execute("candidate/test-" + case["name"], baseline, case["test"])
            stdout = Path(result["stdout"]).read_text(errors="replace")
            require(not result["timed_out"] and result["exit_code"] == 0 and harness_summary(stdout, "ok")
                and re.search(r"test " + re.escape(case["test"]) + r" \.\.\. ok", stdout),
                f"candidate exact test did not pass: {case['test']}")
            manifest["positive_results"].append({"test": case["test"], "status": "passed", "binary_sha256": baseline["sha256"],
                "command": result["name"]})
            save()

        for case in protocol["cases"]:
            name = case["name"]
            patch = common / case["patch"]
            snapshot(name + "-before-patch")
            checked(name + "/apply-check", ["git", "apply", "--check", "--whitespace=error", str(patch)], source)
            outcome = {"name": name, "test": case["test"], "status": "running", "restored": False}
            manifest["negative_results"].append(outcome)
            try:
                checked(name + "/apply", ["git", "apply", "--whitespace=error", str(patch)], source)
                negative = build(name, case)
                require(negative["sha256"] != baseline["sha256"], "negative test ELF is identical to the candidate ELF")
                result = execute(name + "/test", negative, case["test"])
                verdict = classify_negative(case, result, protocol)
                outcome.update(status="expected-regression-observed", verdict=verdict,
                    binary_sha256=negative["sha256"], command=result["name"])
                write_json(out / name / "verdict.json", verdict)
            except BaseException as failure:
                outcome.update(status="invalid-or-inconclusive", error=repr(failure))
                raise
            finally:
                observed = sha(source / case["production_path"])
                outcome["before_restore_sha256"] = observed
                if observed == case["negative_sha256"]:
                    checked(name + "/restore-check", ["git", "apply", "--reverse", "--check", str(patch)], source)
                    checked(name + "/restore", ["git", "apply", "--reverse", str(patch)], source)
                else:
                    require(observed == case["candidate_sha256"],
                            "source has unexpected bytes after patch attempt; refusing a broad reset")
                snapshot(name + "-restored")
                outcome["restored"] = True
                save()
        final = snapshot("final-restored")
        require(all(outcome["restored"] and outcome["status"] == "expected-regression-observed"
            for outcome in manifest["negative_results"]), "not all controls completed and restored")
        require(all(sha(common / name) == expected for name, expected in manifest["common_files"].items()), "frozen control input changed")
        manifest.update(status="complete", finished=now(), final_source=final,
            controls_proved=True, tests_and_hooks_identical_across_all_stages=True)
        save()
        inventory = {str(path.relative_to(out)): {"sha256": sha(path), "bytes": path.stat().st_size}
            for path in out.rglob("*") if path.is_file()}
        write_json(out / "evidence-sha256.json", inventory)
        print(json.dumps({"status": "complete", "output": str(out)}), flush=True)
        return 0
    except BaseException as failure:
        manifest.update(status="failed", failed_at=now(), error=repr(failure), traceback=traceback.format_exc())
        save()
        print(json.dumps({"status": "failed", "error": repr(failure), "output": str(out)}), file=sys.stderr, flush=True)
        return 130 if isinstance(failure, KeyboardInterrupt) else 1


if __name__ == "__main__":
    raise SystemExit(main())
