#!/usr/bin/env python3
"""Run the two common EVALSHA public oracles on two frozen full-feature arms.

Reuses Session D's running-detail gate helpers and owned-child cleanup. This is
an O0 correctness gate, not a benchmark. Build errors and timeouts remain failed
or inconclusive stages, never evidence of an intended semantic regression.
"""
import argparse
from collections import Counter
import fcntl
import importlib.util
import json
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


HERE = Path(__file__).resolve().parent
HELPER = HERE.parent / "running_details/run_running_negative.py"
sys.dont_write_bytecode = True
SPEC = importlib.util.spec_from_file_location("session_d_running_gate", HELPER)
BASE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(BASE)
require, sha, now, write_json, git = BASE.require, BASE.sha, BASE.now, BASE.write_json, BASE.git


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", type=Path, required=True)
    parser.add_argument("--parent", required=True)
    parser.add_argument("--candidate", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    protocol = json.loads((HERE / "protocol.json").read_text())
    require(sys.platform == "linux" and sys.version_info[:2] == (3, 12), "Linux and Python 3.12 are required")
    require(protocol["schema"] == "pr158.evalsha-identity-gates.v1", "unexpected protocol")
    require(sha(HELPER) == protocol["inherited_helper_sha256"], "inherited gate helper changed")
    repo, out = args.repository.resolve(), args.output.resolve()
    temp = Path(os.environ["RUNNER_TEMP"]).resolve()
    work = temp / "pr158-evalsha-identity-correctness"
    source, target = work / "source", work / "target"
    require(not work.exists() and not out.exists(), "refusing to overwrite a workspace or evidence")
    require(not out.is_relative_to(work) and not work.is_relative_to(out), "work/evidence paths overlap")
    require(not work.is_relative_to(repo) and not repo.is_relative_to(work), "work/source repository paths overlap")
    require(not out.is_relative_to(repo) and not repo.is_relative_to(out), "evidence/source repository paths overlap")
    for role, requested in [("parent", args.parent), ("candidate", args.candidate)]:
        require(re.fullmatch(r"[0-9a-f]{40}", requested), "an exact complete commit SHA is required")
        require(requested == protocol[role]["commit"], f"{role} differs from the frozen protocol")
        require(git(repo, "rev-parse", requested + "^{commit}").decode().strip() == requested, f"missing {role} commit")
    require(not git(repo, "status", "--porcelain=v1", "--untracked-files=normal"), "tool checkout is dirty")
    out.mkdir(parents=True)
    manifest = dict(schema="pr158.evalsha-identity-gates-run.v1", status="running", started=now(),
                    parent=args.parent, candidate=args.candidate, tool_commit=git(repo, "rev-parse", "HEAD").decode().strip(),
                    runner_sha256=sha(__file__), inherited_helper_sha256=sha(HELPER),
                    protocol_sha256=sha(HERE / "protocol.json"), commands=[], arms=[],
                    source_directory=str(source), target_directory=str(target),
                    scope="O0 full-feature public correctness only; no performance, TCP or persistence claim",
                    restored_parent=False)

    def save():
        write_json(out / "manifest.json", manifest)

    save()
    lease = None
    env = os.environ.copy()
    removed = []
    for key in list(env):
        if key == "CARGO" or key.startswith(("CARGO_", "RUST")):
            removed.append(key)
            del env[key]
    try:
        lease_path = temp / "pr158-lua-heavy.lock"
        lease = lease_path.open("a")
        fcntl.flock(lease.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        manifest["exclusive_lease"] = str(lease_path)
        work.mkdir()
        toolchain = Path(subprocess.check_output(
            ["rustup", "which", "--toolchain", "1.100.0", "rustc"], text=True, timeout=30).strip()).resolve().parent
        env.update(BASE.PROFILE)
        for profile in ["DEV", "TEST"]:
            env[f"CARGO_PROFILE_{profile}_DEBUG_ASSERTIONS"] = "true"
            env[f"CARGO_PROFILE_{profile}_OVERFLOW_CHECKS"] = "true"
        env.update(CARGO_BUILD_JOBS=str(min(2, len(os.sched_getaffinity(0)))), CARGO_HOME=str(work / "cargo-home"),
                   CARGO_TARGET_DIR=str(target), CARGO_TERM_COLOR="never", RUSTC=str(toolchain / "rustc"),
                   RUSTDOC=str(toolchain / "rustdoc"), RUST_BACKTRACE="1", PYTHONDONTWRITEBYTECODE="1",
                   PATH=str(toolchain) + os.pathsep + env.get("PATH", ""))
        manifest.update(environment={key: env[key] for key in env if key.startswith(("CARGO_", "RUST"))},
                        removed_environment_names=sorted(removed))
        common = out / "common"
        common.mkdir()
        for path in [Path(__file__), HELPER, HERE / "protocol.json"]:
            shutil.copyfile(path, common / path.name)
        manifest["common_files"] = {path.name: sha(path) for path in common.iterdir()}

        def stop_owned(process):
            try:
                BASE.stop_group(process)
            except BaseException:
                manifest["child_cleanup_failed"] = True
                raise

        def command(name, argv, cwd, timeout=120, expected_binary=None):
            directory = out / name
            directory.mkdir(parents=True, exist_ok=False)
            record = dict(name=name, argv=[str(arg) for arg in argv], cwd=str(cwd), started=now(),
                          timeout_seconds=timeout, timed_out=False, exit_code=None)
            manifest["commands"].append(record)
            save()
            print(json.dumps({"stage": name, "utc": now()}), flush=True)
            process = None
            start = time.monotonic_ns()
            try:
                if expected_binary:
                    record["binary_expected_sha256"] = expected_binary["sha256"]
                    record["binary_before_sha256"] = sha(expected_binary["path"])
                    require(record["binary_before_sha256"] == expected_binary["sha256"], "ELF changed before execution")
                with (directory / "stdout").open("wb") as stdout, (directory / "stderr").open("wb") as stderr:
                    process = subprocess.Popen(record["argv"], cwd=cwd, env=env, stdout=stdout, stderr=stderr,
                                               start_new_session=True)
                    record["pid"] = process.pid
                    try:
                        process.wait(timeout=timeout)
                    except subprocess.TimeoutExpired:
                        record["timed_out"] = True
                        stop_owned(process)
                    if process.returncode != 0:
                        stop_owned(process)
                    record["exit_code"] = process.returncode
            except BaseException as error:
                record["error"] = repr(error)
                if process is not None:
                    stop_owned(process)
                    record["exit_code"] = process.returncode
                raise
            finally:
                record.update(finished=now(), wall_ns=time.monotonic_ns() - start)
                for stream in ["stdout", "stderr"]:
                    if (directory / stream).exists():
                        record[stream + "_sha256"] = sha(directory / stream)
                if expected_binary:
                    try:
                        record["binary_after_sha256"] = sha(expected_binary["path"])
                    except OSError as error:
                        record["binary_after_error"] = repr(error)
                write_json(directory / "command.json", record)
                save()
            if expected_binary:
                require(record.get("binary_after_sha256") == expected_binary["sha256"], "ELF changed during execution")
            require(not record["timed_out"], f"{name}: timeout is inconclusive")
            require(record["exit_code"] == 0, f"{name}: actual exit {record['exit_code']}; not a passing gate")
            return directory

        def snapshot(role, label, retain=False):
            expected = protocol[role]
            require(git(source, "rev-parse", "HEAD").decode().strip() == expected["commit"], "wrong checked-out commit")
            require(not git(source, "status", "--porcelain=v1", "--untracked-files=normal"), "source tree was modified")
            wanted = dict(protocol["common_source_files"])
            wanted.update(expected["changed_source_files"])
            observed = {}
            folder = out / role / "source" / label
            folder.mkdir(parents=True)
            for relative, identity in wanted.items():
                path = source / relative
                observed[relative] = dict(sha256=sha(path), bytes=path.stat().st_size)
                require(observed[relative] == identity, f"{role}: source bytes differ for {relative}")
                if retain:
                    destination = folder / "files" / relative
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(path, destination)
                    require(sha(destination) == identity["sha256"], "source copy differs")
            result = dict(commit=expected["commit"], tree=git(source, "rev-parse", "HEAD^{tree}").decode().strip(),
                          source_files=observed, clean=True)
            require(result["tree"] == expected["tree"], "wrong source tree")
            write_json(folder / "identity.json", result)
            return result

        def source_manifest(role, stage):
            folder = command(role + "/manifest-" + stage,
                             [sys.executable, "tools/source_manifest.py", "check"], source)
            result = json.loads((folder / "stdout").read_text())
            require(result["passed"] and result["files"] == protocol["source_manifest_file_count"], "full source manifest failed")

        def interrupted(signum, _frame):
            raise InterruptedError(f"received signal {signum}")

        signal.signal(signal.SIGTERM, interrupted)
        command("rustc-version", [toolchain / "rustc", "-Vv"], repo)
        command("cargo-version", [toolchain / "cargo", "-V"], repo)
        require("release: 1.100.0\n" in (out / "rustc-version/stdout").read_text(), "wrong Rust version")
        require((out / "cargo-version/stdout").read_text().startswith("cargo 1.100.0 "), "wrong Cargo version")
        changed = git(repo, "diff", "--name-only", args.parent, args.candidate).decode().splitlines()
        require(changed == protocol["production_delta_paths"], "unexpected candidate changes")
        command("production-diff", ["git", "diff", "--binary", args.parent, args.candidate], repo)
        command("worktree-add", ["git", "worktree", "add", "--detach", str(source), args.parent], repo)
        try:
            signatures = None
            for role in ["parent", "candidate"]:
                if role == "candidate":
                    command("candidate-checkout", ["git", "checkout", "--detach", args.candidate], source)
                before = snapshot(role, "before", retain=True)
                source_manifest(role, "before")
                build = command(role + "/build", [toolchain / "cargo", "test", "--locked", "--all-features",
                                "-p", "nazo-state-server", "--test", "lua_runtime", "--no-run",
                                "--message-format=json-render-diagnostics"], source, protocol["build_timeout_seconds"])
                rows = [json.loads(line) for line in (build / "stdout").read_text().splitlines() if line.strip()]
                require(any(row.get("reason") == "build-finished" and row.get("success") is True for row in rows),
                        "missing successful Cargo build-finished record")
                artifacts = [row for row in rows if row.get("reason") == "compiler-artifact"]
                write_json(out / role / "cargo-artifacts.json", artifacts)
                found = [row for row in artifacts if row["target"]["name"] == "lua_runtime"
                         and row["target"]["kind"] == ["test"] and row["profile"]["test"] and row.get("executable")
                         and Path(row["manifest_path"]).resolve() == source / "crates/nazo-state-server/Cargo.toml"]
                require(len(found) == 1, "expected exactly one lua_runtime test ELF")
                artifact = found[0]
                profile = artifact["profile"]
                require(str(profile["opt_level"]) == "0" and profile["debuginfo"] == 1
                        and profile["debug_assertions"] and profile["overflow_checks"], "wrong actual test profile")
                declared = set(tomllib.loads((source / "crates/nazo-state-server/Cargo.toml").read_text())["features"])
                require(set(artifact["features"]) == declared, "test ELF lacks actual all-features build")
                for package, features in protocol["required_package_features"].items():
                    actual = [row for row in artifacts if tomllib.loads(Path(row["manifest_path"]).read_text())["package"]["name"] == package]
                    require(actual and all(set(row["features"]) == set(features) for row in actual),
                            f"actual {package} feature mismatch")
                signature = sorted(json.dumps({key: row[key] for key in ["package_id", "target", "features", "profile"]}, sort_keys=True)
                                   for row in artifacts)
                if signatures is None:
                    signatures = signature
                require(signature == signatures, "the two arms have different actual build feature/profile/dependency signatures")
                write_json(out / role / "cargo-signatures.json", signature)
                binary = Path(artifact["executable"])
                require(binary.resolve().is_relative_to(target), "Cargo selected an executable outside the private target")
                with binary.open("rb") as stream:
                    require(stream.read(4) == b"\x7fELF", "selected artifact is not ELF")
                identity = dict(path=str(binary), bytes=binary.stat().st_size, sha256=sha(binary), artifact=artifact)
                write_json(out / role / "test-binary.json", identity)
                require(snapshot(role, "after-build") == before, "source changed while building")
                listing = command(role + "/list", [binary, "--list", "--color", "never"], source, expected_binary=identity)
                text = (listing / "stdout").read_text()
                listed = re.findall(r"^(.+): test$", text, re.MULTILINE)
                count = protocol["expected_listed_tests"]
                require(len(listed) == count and len(set(listed)) == count, "unexpected/duplicate test listing")
                require(re.search(rf"^{count} tests, 0 benchmarks$", text, re.MULTILINE), "test listing total differs")
                require(set(protocol["tests"]) <= set(listed), "declared exact tests are missing")
                arm = dict(role=role, commit=protocol[role]["commit"], passed=False, source=before,
                           binary=identity, listed_tests=listed, tests=[])
                manifest["arms"].append(arm)
                save()
                for ordinal, test in enumerate(protocol["tests"]):
                    result = command(f"{role}/test-{ordinal + 1}", [binary, test, "--exact", "--nocapture",
                                     "--test-threads=1", "--color", "never"], source, protocol["test_timeout_seconds"],
                                     expected_binary=identity)
                    text = (result / "stdout").read_text()
                    observed = re.findall(r"^test (.+?) \.\.\. (ok|FAILED|ignored)\s*$", text, re.MULTILINE)
                    require(Counter(observed) == Counter([(test, "ok")]), "wrong exact test result")
                    summary = re.findall(r"^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; (\d+) filtered out;", text, re.MULTILINE)
                    require(summary == [str(count - 1)], "exact execution count/filtered count differs")
                    arm["tests"].append(dict(name=test, passed=True, command=str(result.relative_to(out)),
                                             filtered=count - 1, binary_unchanged=True))
                    save()
                source_manifest(role, "after")
                require(snapshot(role, "after-tests") == before, "source changed during execution")
                arm["passed"] = True
                save()
            require(sum(len(arm["tests"]) for arm in manifest["arms"]) == 4, "not all four exact executions completed")
            manifest["status"] = "complete"
        finally:
            # Neither arm is patched. Restore only the private checkout ref,
            # and only after owned build/test children have been stopped.
            require(not manifest.get("child_cleanup_failed"), "child cleanup was inconclusive; refusing source restoration")
            require(not git(source, "status", "--porcelain=v1", "--untracked-files=normal"),
                    "unexpected source changes: refusing to reset them during restoration")
            command("restore-parent", ["git", "checkout", "--detach", args.parent], source)
            manifest["restored_source"] = snapshot("parent", "restored")
            source_manifest("parent", "restored")
            manifest["restored_parent"] = True
        require(all(sha(common / name) == expected for name, expected in manifest["common_files"].items()), "frozen tools changed")
    except BaseException as error:
        manifest.update(status="failed", error=repr(error), traceback=traceback.format_exc())
    finally:
        manifest["finished"] = now()
        manifest["passed"] = manifest["status"] == "complete" and manifest["restored_parent"]
        save()
        inventory = {str(path.relative_to(out)): dict(sha256=sha(path), bytes=path.stat().st_size)
                     for path in sorted(out.rglob("*")) if path.is_file()}
        write_json(out / "evidence-sha256.json", inventory)
        if lease is not None:
            lease.close()
    print(json.dumps({"passed": manifest["passed"], "output": str(out), "error": manifest.get("error")}), flush=True)
    return 0 if manifest["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
