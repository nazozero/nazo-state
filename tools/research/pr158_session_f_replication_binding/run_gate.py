#!/usr/bin/env python3
"""Run common Replication ownership/resource oracles on isolated Linux CI.

The plan contains parent/candidate (full commit IDs; candidate may be HEAD),
oracle_files, production_delta, cases [{name}], minimum_replication_tests for
all/replication feature sets, and minimum_cluster_tests. Both commits carry
byte-identical
oracle files, and both original manifests and clean worktrees are checked.
Source is never overlaid. No source, archive, or executable travels through a
model or a GitHub contents API.

Both arms must pass every selected exact common oracle. Compilation errors,
timeouts, ignored tests and zero matches never pass. This is mechanical resource
and correctness evidence, with no throughput claim.
The output directory must be new. Its sources/ and target/ directories contain
the worktrees and build files and may be excluded from uploaded evidence; all
source identity receipts and logs live outside those directories. Actual frozen
test ELFs live in elf/ and are included in the original Actions artifacts.
"""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import platform
import re
import shlex
import shutil
import signal
import subprocess
import sys
import time
import tomllib
import traceback

sys.dont_write_bytecode = True
TOOLCHAIN = "1.100.0"
PACKAGE = "nazo-state-server"
MANIFEST = "docs/convergence/source-manifest.json"
CARGO_VERBOSE_SCRIPT = re.compile(
    r"\[([A-Za-z0-9_-]+) ([0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?)\] (.*)"
)
FEATURE_SETS = {"all", "replication"}
RESOURCE_SCHEMA = "pr158-follower-binding-metrics-v1"
RESOURCE_MARKER = "F_BINDING_METRICS_JSON"
RESOURCE_POLICY = {
    "schema": "pr158-follower-binding-resource-policy-v1",
    "follower_bytes_nonincreasing": True,
    "initialize_allocations": {"parent": 2, "candidate": 0},
    "initialize_reallocations": 0,
    "candidate_initialize_live_bytes": 0,
    "candidate_initialize_live_allocations": 0,
    "cold_allocation_reduction": 2,
    "cold_requested_bytes_nonincreasing": True,
    "cold_reallocations_nonincreasing": True,
    "cold_live_bytes": 0,
    "cold_live_allocations": 0,
    "lifecycle_strong": 1,
    "lifecycle_drops": 1,
    "lifecycle_unavailable": True,
}
SUMMARY = re.compile(
    r"^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; "
    r"(\d+) ignored; (\d+) measured; (\d+) filtered out; finished in [^\n]+$",
    re.MULTILINE,
)


class GateError(RuntimeError):
    pass


def require(condition, message):
    if not condition:
        raise GateError(message)


def utc():
    return datetime.now(timezone.utc).isoformat(timespec="microseconds")


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def identity(path):
    path = Path(path)
    if not path.exists():
        return None
    require(path.is_file() and not path.is_symlink(), f"not a regular source file: {path}")
    return {"bytes": path.stat().st_size, "sha256": digest(path)}


def save(path, value):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n")
    temporary.replace(path)


def relative_path(value):
    require(isinstance(value, str) and value, "source paths must be nonempty strings")
    path = PurePosixPath(value)
    require(not path.is_absolute() and ".." not in path.parts and ".git" not in path.parts
            and str(path) == value and "\\" not in value, f"unsafe source path: {value!r}")
    return value


def validate_plan(plan):
    require(isinstance(plan, dict), "plan must be an object")
    require(json.dumps(plan.get("resource_policy"), sort_keys=True) == json.dumps(RESOURCE_POLICY, sort_keys=True),
            "resource_policy must match the independently frozen mechanical acceptance contract")
    for role in ("parent", "candidate"):
        ref = plan.get(role)
        require(isinstance(ref, str) and (re.fullmatch(r"[0-9a-f]{40}", ref)
                or role == "candidate" and ref == "HEAD"), f"invalid immutable {role} ref")
    for key in ("oracle_files", "production_delta"):
        paths = plan.get(key)
        require(isinstance(paths, list) and paths, f"{key} must be a nonempty list")
        for value in paths:
            relative_path(value)
        require(len(paths) == len(set(paths)), f"duplicate {key} paths")
    require(not set(plan["oracle_files"]) & set(plan["production_delta"]),
            "oracle_files and production_delta must be disjoint")
    require(isinstance(plan.get("minimum_cluster_tests"), int)
            and not isinstance(plan["minimum_cluster_tests"], bool)
            and plan["minimum_cluster_tests"] > 0, "minimum_cluster_tests must be positive")
    minimum = plan.get("minimum_replication_tests")
    require(isinstance(minimum, dict) and set(minimum) == FEATURE_SETS
            and all(isinstance(value, int) and not isinstance(value, bool) and value > 0 for value in minimum.values()),
            "minimum_replication_tests needs positive all/replication counts")
    cases = plan.get("cases")
    require(isinstance(cases, list) and cases, "cases must be nonempty")
    names = set()
    for case in cases:
        require(isinstance(case, dict), "each case must be an object")
        name = case.get("name")
        require(isinstance(name, str) and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)+", name),
                f"case needs a fully qualified Rust test name: {name!r}")
        require(name not in names, f"duplicate case: {name}")
        names.add(name)
        require(case.get("parent", "pass") == "pass", f"both arms must pass the common oracle: {name}")
        features = case.get("features", sorted(FEATURE_SETS))
        require(isinstance(features, list) and features and set(features) <= FEATURE_SETS
                and len(features) == len(set(features)), f"invalid oracle feature selection: {name}")
        if "receipt_marker" in case:
            marker = case["receipt_marker"]
            require(isinstance(marker, str) and marker.strip() and "\n" not in marker and "\r" not in marker,
                    f"invalid resource receipt marker: {name}")
        if "receipt_schema" in case:
            require(case.get("receipt_marker") == RESOURCE_MARKER and case["receipt_schema"] == RESOURCE_SCHEMA,
                    f"unsupported resource receipt schema: {name}")
    for features in FEATURE_SETS:
        require(selected_cases(plan, features), f"no common oracle for feature set {features}")
        require(sum(case.get("receipt_marker") == RESOURCE_MARKER for case in selected_cases(plan, features)) == 1,
                f"feature set {features} needs exactly one common mechanical resource oracle")
    return plan


def selected_cases(plan, features):
    return [case for case in plan["cases"] if features in case.get("features", FEATURE_SETS)]


def stop_group(child):
    # Signal descendants even when the leader has exited. Every command owns its
    # own session; never select processes by name or kill other sessions' work.
    try:
        os.killpg(child.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    if child.poll() is None:
        try:
            child.wait(timeout=5)
        except subprocess.TimeoutExpired:
            pass
    try:
        os.killpg(child.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    child.wait(timeout=5)


def run(command, *, cwd, directory, timeout, env=None):
    directory.mkdir(parents=True, exist_ok=False)
    receipt = {"command": [str(x) for x in command], "cwd": str(cwd),
               "started_utc": utc(), "timeout_seconds": timeout, "timed_out": False}
    child = None
    start = time.monotonic()
    try:
        with (directory / "stdout.log").open("wb") as out, (directory / "stderr.log").open("wb") as err:
            child = subprocess.Popen(receipt["command"], cwd=cwd, env=env,
                                     stdout=out, stderr=err, start_new_session=True)
            try:
                receipt["returncode"] = child.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                receipt["timed_out"] = True
    except BaseException as error:
        receipt["exception"] = {"error": repr(error), "traceback": traceback.format_exc()}
        raise
    finally:
        if child is not None:
            try:
                stop_group(child)
                receipt.setdefault("returncode", child.returncode)
            except BaseException as error:
                receipt["cleanup_error"] = repr(error)
        receipt["ended_utc"] = utc()
        receipt["elapsed_seconds"] = time.monotonic() - start
        save(directory / "command.json", receipt)
    return receipt


def successful(receipt, label):
    require(not receipt.get("timed_out") and not receipt.get("cleanup_error")
            and receipt.get("returncode") == 0, f"{label} failed; see retained command/logs")


def git(repo, arguments, directory):
    receipt = run(["git", *arguments], cwd=repo, directory=directory, timeout=180)
    successful(receipt, "git " + arguments[0])
    return (directory / "stdout.log").read_text().strip()


def resolve(repo, ref, directory):
    receipt = run(["git", "rev-parse", "--verify", ref + "^{commit}"], cwd=repo,
                  directory=directory / "resolve-local", timeout=30)
    successful(receipt, "resolve commit from checkout; the workflow must fetch both exact refs")
    value = (directory / "resolve-local/stdout.log").read_text().strip()
    require(re.fullmatch(r"[0-9a-f]{40}", value), "git did not resolve one commit ID")
    if ref != "HEAD":
        require(value == ref, "resolved commit differs from the requested SHA")
    return value


def source_input(path):
    # In addition to Rust, bind manifests, build scripts, embedded source assets
    # and project compiler configuration. Evidence/workflow-only differences do
    # not become unexplained production changes.
    return (path.startswith(("src/", "crates/", "tests/", "examples/", ".cargo/"))
            or path.endswith(".rs") or Path(path).name in
            {"Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml", "build.rs"})


def prepare_sources(args, plan, output, work):
    source = output / "meta" / "sources"
    trees, snapshots, commits = {}, {}, {}
    for role in ("parent", "candidate"):
        commits[role] = resolve(args.repo, plan[role], source / role)
        path = work / role
        git(args.repo, ["worktree", "add", "--detach", str(path), commits[role]], source / role / "checkout")
        git(path, ["sparse-checkout", "disable"], source / role / "full-checkout")
        tree = git(path, ["rev-parse", "HEAD", "HEAD^{tree}"], source / role / "tree").splitlines()
        require(tree[0] == commits[role], f"{role} checkout identity mismatch")
        check = run([sys.executable, "-B", "tools/source_manifest.py", "check"], cwd=path,
                    directory=source / role / "manifest-check", timeout=180)
        successful(check, f"{role} original source manifest")
        checked = json.loads((source / role / "manifest-check/stdout.log").read_text())
        require(checked.get("passed") is True and checked.get("failures") == [],
                f"{role} manifest did not prove the original tree")
        status = git(path, ["status", "--porcelain=v1", "--untracked-files=all"],
                     source / role / "verified-clean-status")
        require(not status, f"{role} original worktree is not clean after its manifest check")
        snapshots[role] = json.loads((path / MANIFEST).read_text())["files"]
        save(source / role / "original-source.json", {"commit": tree[0], "tree": tree[1],
             "manifest": identity(path / MANIFEST), "checked_files": checked["files"]})
        trees[role] = path
    require(commits["parent"] != commits["candidate"], "parent and candidate are identical commits")
    common_oracles = {}
    for name in plan["oracle_files"]:
        common_oracles[name] = identity(trees["parent"] / name)
        require(common_oracles[name] is not None, f"missing original parent oracle: {name}")
        require(identity(trees["candidate"] / name) == common_oracles[name],
                f"original immutable oracle files differ: {name}; source overlay is forbidden")
    paths = sorted(set(snapshots["parent"]) | set(snapshots["candidate"]) | set(plan["oracle_files"]))
    actual = {role: {name: identity(path / name) for name in paths if source_input(name)}
              for role, path in trees.items()}
    changed = sorted(name for name in actual["parent"] if actual["parent"][name] != actual["candidate"][name])
    save(source / "paired-source.json", {"commits": commits, "common_oracles": common_oracles,
         "source_overlay": False, "original_worktrees_clean": True,
         "source_inputs": actual, "actual_production_delta": changed,
         "declared_production_delta": sorted(plan["production_delta"]),
         "both_original_manifests_checked_before_build": True})
    require(changed == sorted(plan["production_delta"]),
            "immutable source differences exceed or omit production_delta")
    return trees, commits, actual, common_oracles


def build_environment(mode, jobs):
    env = os.environ.copy()
    removed = []
    for key in list(env):
        if (key.startswith(("CARGO_PROFILE_", "CARGO_BUILD_")) or key in
            {"RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS", "RUSTC_WRAPPER",
             "RUSTC_WORKSPACE_WRAPPER", "RUSTC", "RUSTDOC", "RUSTUP_TOOLCHAIN", "RUSTC_BOOTSTRAP",
             "CARGO", "CARGO_BUILD_TARGET", "CARGO_TARGET_DIR"}
            or key.startswith("CARGO_TARGET_") and key.endswith("_RUSTFLAGS")):
            removed.append(key)
            del env[key]
    prefix = "CARGO_PROFILE_TEST_" if mode == "debug" else "CARGO_PROFILE_RELEASE_"
    selected = {"CARGO_BUILD_JOBS": str(jobs), "CARGO_INCREMENTAL": "0", "RUST_BACKTRACE": "1",
                "CARGO_TERM_COLOR": "never", "LC_ALL": "C", "TZ": "UTC",
                prefix + "OPT_LEVEL": "0" if mode == "debug" else "3",
                prefix + "DEBUG": "0", prefix + "LTO": "off", prefix + "CODEGEN_UNITS": "128",
                prefix + "DEBUG_ASSERTIONS": "true" if mode == "debug" else "false",
                prefix + "OVERFLOW_CHECKS": "true" if mode == "debug" else "false",
                prefix + "INCREMENTAL": "false"}
    env.update(selected)
    return env, {"set": selected, "removed_inherited_keys": sorted(removed)}


def cargo_artifact(log, source, verbose_output=None):
    artifacts, errors, finished, workspace = [], [], [], []
    with log.open() as stream:
        for number, line in enumerate(stream, 1):
            if not line.strip():
                continue
            try:
                event = json.loads(line)
            except json.JSONDecodeError as error:
                match = CARGO_VERBOSE_SCRIPT.fullmatch(line.rstrip("\r\n"))
                if match is None:
                    raise GateError(f"unrecognized non-JSON Cargo output at line {number}") from error
                if verbose_output is not None:
                    verbose_output.append({"line": number, "text": line.rstrip("\r\n"),
                                           "package": match[1], "version": match[2]})
                continue
            require(isinstance(event, dict), f"unexpected Cargo JSON type at line {number}")
            if event.get("reason") == "build-finished":
                finished.append(event)
            if event.get("reason") == "compiler-message" and event.get("message", {}).get("level") == "error":
                errors.append(event)
            if event.get("reason") == "compiler-artifact":
                path = Path(event.get("target", {}).get("src_path", "")).resolve()
                if path.is_relative_to(source):
                    require(event.get("fresh") is False, "a workspace source artifact was reused in a fresh target")
                    workspace.append(event)
            if (event.get("reason") == "compiler-artifact" and event.get("executable")
                    and event.get("target", {}).get("name", "").replace("-", "_") == PACKAGE.replace("-", "_")
                    and event.get("profile", {}).get("test") is True
                    and "lib" in event.get("target", {}).get("kind", [])):
                artifacts.append(event)
    require(not errors and len(finished) == 1 and finished[0].get("success") is True,
            "Cargo did not report one successful, error-free build")
    require(len(artifacts) == 1, "expected exactly one actual server libtest artifact")
    artifact = artifacts[0]
    require(Path(artifact["target"]["src_path"]).resolve() == source / "crates/nazo-state-server/src/lib.rs",
            "libtest artifact belongs to a different source checkout")
    require(artifact.get("fresh") is False, "the paired source must actually compile in this run")
    require(workspace, "no workspace compilation artifacts")
    return artifact, workspace


def expected_service_features(source, selection):
    declared = tomllib.loads((source / "crates/nazo-state-server/Cargo.toml").read_text())["features"]
    if selection == "all":
        return sorted(declared)
    require(selection == "replication" and "replication" in declared, "unknown feature selection")
    pending, selected = ["replication"], set()
    while pending:
        name = pending.pop()
        if name in selected:
            continue
        selected.add(name)
        pending.extend(value for value in declared[name] if value in declared)
    return sorted(selected)


def rustc_receipt(log, mode):
    commands = []
    for line in log.read_text(errors="replace").splitlines():
        stripped = line.strip()
        if not stripped.startswith("Running `") or not stripped.endswith("`"):
            continue
        command = stripped[len("Running `"):-1]
        tokens = shlex.split(command)
        if "--crate-name" in tokens and tokens[tokens.index("--crate-name") + 1] == "nazo_state_server" and "--test" in tokens:
            commands.append((command, tokens))
    require(len(commands) == 1, "missing or ambiguous actual server libtest rustc command")
    command, tokens = commands[0]
    codegen = {}
    features = []
    for index, token in enumerate(tokens):
        option = tokens[index + 1] if token == "-C" else token[2:] if token.startswith("-C") else None
        if option:
            key, _, value = option.partition("=")
            require(key not in codegen, f"ambiguous repeated rustc codegen flag: {key}")
            codegen[key] = value
        if token == "--cfg":
            match = re.fullmatch(r'feature="([^"]+)"', tokens[index + 1])
            if match:
                features.append(match[1])
    require(codegen.get("opt-level", "0") == ("0" if mode == "debug" else "3"), "actual rustc opt-level mismatch")
    require(codegen.get("codegen-units") == "128", "actual rustc codegen-units mismatch")
    require(codegen.get("lto", "off") == "off", "actual rustc LTO was not off")
    require(codegen.get("debuginfo", "0") == "0", "actual rustc debuginfo was not zero")
    return {"command": command, "tokens": tokens, "codegen": codegen, "features": sorted(features)}


def build(args, source, mode, role, output, work):
    directory = output / args.features / mode / role / "build"
    env, selected = build_environment(mode, args.jobs)
    target = output / "target" / "build" / args.features / mode / role
    require(not target.exists(), "each arm needs an absent independent Cargo target")
    feature_args = ["--all-features"] if args.features == "all" else ["--no-default-features", "--features", "replication"]
    command = ["cargo", "+" + TOOLCHAIN, "test", "-p", PACKAGE, "--lib", *feature_args,
               "--no-run", "--locked", "--message-format=json", "--verbose",
               "--target-dir", str(target)]
    if mode == "optimized":
        command.append("--release")
    receipt = run(command, cwd=source, directory=directory, timeout=args.build_timeout, env=env)
    save(directory / "environment.json", selected)
    successful(receipt, f"{mode}/{role} compilation")
    verbose = []
    try:
        artifact, workspace = cargo_artifact(directory / "stdout.log", source, verbose)
    finally:
        save(directory / "cargo-verbose-script-lines.json", verbose)
    profile = artifact["profile"]
    require(str(profile["opt_level"]) == ("0" if mode == "debug" else "3")
            and profile["debuginfo"] == 0 and profile["debug_assertions"] == (mode == "debug")
            and profile["overflow_checks"] == (mode == "debug"), "actual Cargo profile mismatch")
    compiler = rustc_receipt(directory / "stderr.log", mode)
    require(compiler["features"] == sorted(artifact["features"]), "rustc/Cargo features differ")
    expected = expected_service_features(source, args.features)
    require(sorted(artifact["features"]) == expected, "actual features differ from the original manifest feature closure")
    original = Path(artifact["executable"])
    with original.open("rb") as stream:
        require(stream.read(4) == b"\x7fELF", "test artifact is not a Linux ELF")
    executable = output / "elf" / args.features / mode / (role + ".elf")
    executable.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(original, executable)
    require(identity(executable) == identity(original), "frozen libtest differs from the actual Cargo artifact")
    result = {"artifact": artifact, "workspace_artifacts": workspace, "rustc": compiler, "elf": identity(executable),
              "feature_selection": args.features, "expected_service_features": expected,
              "independent_target_initially_absent": True, "cargo_verbose_script_lines": verbose,
              "frozen_executable": str(executable), "original_executable": str(original),
              "cargo_stdout": identity(directory / "stdout.log"), "cargo_stderr": identity(directory / "stderr.log")}
    save(directory / "artifact.json", result)
    return executable, result, env


def summaries(text):
    found = list(SUMMARY.finditer(text))
    require(len(found) == 1, f"expected one libtest summary, found {len(found)}")
    match = found[0]
    return dict(zip(("status", "passed", "failed", "ignored", "measured", "filtered_out"),
                    (match[1], *(int(match[i]) for i in range(2, 7)))))


def passing_outer_stdout(text, selected, total_tests):
    """Validate one outer libtest stream, including every selected test name."""
    summary = summaries(text)
    require(summary["status"] == "ok" and summary["failed"] == summary["ignored"] == summary["measured"] == 0,
            "outer libtest failed or skipped tests")
    require(selected and summary["passed"] == len(selected)
            and summary["filtered_out"] == total_tests - len(selected), "outer libtest counts differ from its actual test list")
    running = re.findall(r"^running ([0-9]+) tests?$", text, re.MULTILINE)
    require(running == [str(len(selected))], "outer libtest running count differs")
    starts = list(re.finditer(r"^test ([A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)+) \.\.\. ", text, re.MULTILINE))
    names = [match[1] for match in starts]
    require(len(names) == len(set(names)) and sorted(names) == sorted(selected),
            "outer libtest names are missing, duplicated or unexpected")
    summary_start = next(SUMMARY.finditer(text)).start()
    for index, match in enumerate(starts):
        end = starts[index + 1].start() if index + 1 < len(starts) else summary_start
        require(match.start() < end <= summary_start, "outer test appears after the summary")
        body = text[match.end():end].strip().splitlines()
        require(body and body[-1] == "ok", "outer test did not finish with ok: " + match[1])
    return {"summary": summary, "tests": names, "summary_stream": "stdout"}


def nested_stderr_receipts(text, selected, total_tests):
    """Keep the existing bounded failover child reports separate from the outer process."""
    markers = list(re.finditer(r"^FAILOVER_LOCK_ORACLE child_timed_out=.*$", text, re.MULTILINE))
    nested = list(SUMMARY.finditer(text))
    require(len(markers) == len(nested), "stderr has an unrecognized or incomplete nested libtest report")
    known = {
        "replication::failover::lock_tests::direct_abort_completes_while_handoff_waits_for_history": "false",
        "replication::failover::lock_tests::exec_abort_completes_while_handoff_waits_for_history": "true",
    }
    receipts = []
    for index, marker in enumerate(markers):
        require(marker[0] == "FAILOVER_LOCK_ORACLE child_timed_out=false scheduled=true status=exit status: 0",
                "nested failover child failed, timed out or did not reach its schedule")
        end = markers[index + 1].start() if index + 1 < len(markers) else len(text)
        block = text[marker.end():end]
        names = re.findall(r"^test (\S+) \.\.\. ", block, re.MULTILINE)
        require(len(names) == 1 and names[0] in known and names[0] in selected,
                "stderr nested child is not a selected bounded failover test")
        parsed = passing_outer_stdout(block, names, total_tests)
        execution = known[names[0]]
        require("FAILOVER_LOCK_ORACLE schedule=ready history_owned=true active_available=true exec=" + execution in block
                and "FAILOVER_LOCK_ORACLE completed exec=" + execution in block,
                "nested child omitted the real lock schedule/completion observations")
        receipts.append({"source_stream": "stderr", "wrapper": "replication/failover/lock_tests.rs::bounded",
                         "marker_line": text.count("\n", 0, marker.start()) + 1,
                         "name": names[0], "summary": parsed["summary"]})
    require(len({row["name"] for row in receipts}) == len(receipts), "duplicate bounded child reports")
    return receipts


def list_tests(executable, source, directory, env):
    receipt = run([str(executable), "--list", "--color=never"], cwd=source,
                  directory=directory, timeout=60, env=env)
    successful(receipt, "list actual libtest names")
    names = parse_test_list((directory / "stdout.log").read_text())
    save(directory / "tests.json", names)
    return set(names)


def parse_test_list(text):
    lines = [line for line in text.splitlines() if line.strip()]
    names = [line[:-6] for line in lines if line.endswith(": test")]
    require(names and len(names) == len(set(names)), "empty or duplicated actual test list")
    totals = [re.fullmatch(r"([0-9]+) tests?, ([0-9]+) benchmarks?", line) for line in lines if not line.endswith(": test")]
    require(len(totals) == 1 and totals[0] is not None, "unrecognized or ambiguous actual --list output")
    require(int(totals[0][1]) == len(names) and int(totals[0][2]) == 0,
            "actual --list count differs from the names or includes benchmarks")
    return names


def run_case(args, executable, source, env, case, role, directory, total_tests):
    receipt = run([str(executable), case["name"], "--exact", "--nocapture", "--test-threads=1", "--color=never"],
                  cwd=source, directory=directory, timeout=args.test_timeout, env=env)
    text = (directory / "stdout.log").read_text(errors="replace") + "\n" + (directory / "stderr.log").read_text(errors="replace")
    result = {"name": case["name"], "expected": "pass", "role": role, "passed": False, "command": receipt}
    try:
        require(not receipt["timed_out"] and not receipt.get("cleanup_error"), "test timed out or cleanup failed")
        summary = summaries(text)
        result["summary"] = summary
        require(summary["ignored"] == summary["measured"] == 0, "ignored/measured tests are not proof")
        require(receipt["returncode"] == 0 and summary["status"] == "ok"
                and summary["passed"] == 1 and summary["failed"] == 0
                and summary["filtered_out"] == total_tests - 1,
                "selected test did not pass exactly once with the actual list count")
        if "receipt_marker" in case:
            resource = parse_resource_receipt(text, case["receipt_marker"])
            if case["receipt_marker"] == RESOURCE_MARKER:
                validate_resource(resource)
            save(directory / "resource-receipt.json", resource)
            result["resource_receipt"] = resource
        result["passed"] = True
    except GateError as error:
        result["error"] = str(error)
    save(directory / "result.json", result)
    return result


def parse_resource_receipt(text, marker):
    lines = [line for line in text.splitlines() if marker in line]
    require(len(lines) == 1 and lines[0].count(marker) == 1, "resource receipt marker must occur exactly once")
    try:
        value = json.loads(lines[0].split(marker, 1)[1])
    except json.JSONDecodeError as error:
        raise GateError("resource receipt is not one complete JSON object") from error
    require(isinstance(value, dict) and value, "resource receipt must be a nonempty object")
    return value


def validate_resource(value):
    require(isinstance(value, dict) and value.get("schema") == RESOURCE_SCHEMA, "unexpected mechanical metric schema")
    def integer(container, key, signed=False):
        item = container.get(key)
        require(type(item) is int and (signed or item >= 0), "invalid mechanical integer: " + key)
        return item
    size, align = integer(value, "follower_bytes"), integer(value, "follower_align")
    require(size > 0 and align > 0 and align & (align - 1) == 0 and size % align == 0, "invalid actual Follower layout")
    counters = ("allocations", "deallocations", "reallocations", "requested_bytes", "released_bytes", "peak_live_bytes")
    for name in ("initialize", "cold_construct_drop"):
        phase = value.get(name)
        require(isinstance(phase, dict) and phase.get("metrics_complete") is True
                and type(phase.get("dropped_events")) is int and phase["dropped_events"] == 0, "incomplete allocation event scope")
        for key in counters:
            integer(phase, key)
        live_bytes, live_allocations = integer(phase, "live_bytes", True), integer(phase, "live_allocations", True)
        require(live_bytes == phase["requested_bytes"] - phase["released_bytes"]
                and live_allocations == phase["allocations"] - phase["deallocations"], "allocation/reallocation conservation differs")
        require(phase["peak_live_bytes"] >= max(0, live_bytes), "allocation peak is below the final live bytes")
        layouts = phase.get("layouts")
        require(isinstance(layouts, list), "allocation layouts must be a list")
        totals = {key: 0 for key in ("allocations", "deallocations", "reallocations_from", "reallocations_to", "requested_bytes", "released_bytes")}
        seen = set()
        for layout in layouts:
            require(isinstance(layout, dict), "allocation layout must be an object")
            size, align = integer(layout, "size"), integer(layout, "align")
            require(align > 0 and align & (align - 1) == 0 and (size, align) not in seen, "duplicate or invalid allocation layout")
            seen.add((size, align))
            for key in ("allocations", "deallocations", "reallocations_from", "reallocations_to"):
                totals[key] += integer(layout, key)
            totals["requested_bytes"] += size * (layout["allocations"] + layout["reallocations_to"])
            totals["released_bytes"] += size * (layout["deallocations"] + layout["reallocations_from"])
        require(all(totals[key] == phase[key] for key in ("allocations", "deallocations", "requested_bytes", "released_bytes"))
                and totals["reallocations_from"] == totals["reallocations_to"] == phase["reallocations"],
                "allocation layout totals differ from the full event counters")
    lifecycle = value.get("lifecycle")
    require(isinstance(lifecycle, dict), "lifecycle receipt missing")
    for key in ("backend_strong_after_initialize", "waiters_strong_after_initialize"):
        require(integer(lifecycle, key) == RESOURCE_POLICY["lifecycle_strong"], "binding retains a shared strong owner")
    for key in ("backend_weak_after_initialize", "waiters_weak_after_initialize"):
        integer(lifecycle, key)
    for key in ("backend_drops_before_follower_drop", "cold_backend_drops"):
        require(integer(lifecycle, key) == RESOURCE_POLICY["lifecycle_drops"], "backend lifecycle drop count differs")
    for key in ("backend_unavailable_before_follower_drop", "waiters_unavailable_with_follower_retained", "follower_unavailable_after_drop"):
        require(lifecycle.get(key) is True, "weak binding changed disappearance semantics: " + key)
    return value


def compare_resources(parent, candidate, policy):
    require(policy == RESOURCE_POLICY, "unfrozen resource policy")
    validate_resource(parent)
    validate_resource(candidate)
    require(candidate["follower_bytes"] <= parent["follower_bytes"], "candidate Follower layout grew")
    for role, value in (("parent", parent), ("candidate", candidate)):
        initialize = value["initialize"]
        require(initialize["allocations"] == policy["initialize_allocations"][role]
                and initialize["reallocations"] == policy["initialize_reallocations"], "actual initialize allocation/reallocation contract differs")
        cold = value["cold_construct_drop"]
        require(cold["live_bytes"] == policy["cold_live_bytes"] and cold["live_allocations"] == policy["cold_live_allocations"],
                "complete cold construct/drop scope retains allocations, including probe Weak headers")
    require(candidate["initialize"]["live_bytes"] == policy["candidate_initialize_live_bytes"]
            and candidate["initialize"]["live_allocations"] == policy["candidate_initialize_live_allocations"], "candidate initialize added retained allocation")
    old, new = parent["cold_construct_drop"], candidate["cold_construct_drop"]
    require(old["allocations"] - new["allocations"] == policy["cold_allocation_reduction"], "full cold scope did not remove exactly two actual allocations")
    require(new["requested_bytes"] <= old["requested_bytes"] and new["reallocations"] <= old["reallocations"],
            "cold allocation work shifted into requested bytes or reallocations")
    return {"passed": True, "policy": policy, "parent": parent, "candidate": candidate,
            "scope": "observed allocator request layouts and Follower layout/lifecycle; not RSS, CPU, throughput or P99"}


def regression(args, executable, source, env, names, prefix, minimum, directory):
    selected = sorted(name for name in names if prefix in name)
    require(selected and len(selected) >= minimum, f"actual {prefix} test list is below its required minimum")
    receipt = run([str(executable), prefix, "--nocapture", "--test-threads=1", "--color=never"],
                  cwd=source, directory=directory, timeout=args.regression_timeout, env=env)
    result = {"passed": False, "command": receipt, "selected_tests": selected,
              "filter": prefix, "minimum_passed": minimum}
    try:
        successful(receipt, "candidate " + prefix + " regression")
        stdout = (directory / "stdout.log").read_text(errors="replace")
        stderr = (directory / "stderr.log").read_text(errors="replace")
        parsed = passing_outer_stdout(stdout, selected, len(names))
        summary = parsed["summary"]
        result["observed_tests"] = parsed["tests"]
        result["summary_stream"] = parsed["summary_stream"]
        result["nested_stderr_reports"] = nested_stderr_receipts(stderr, selected, len(names))
        result["summary"] = summary
        require(summary["status"] == "ok" and summary["failed"] == summary["ignored"] == summary["measured"] == 0,
                prefix + " regression failed or skipped tests")
        require(summary["passed"] == len(selected) and summary["passed"] >= minimum
                and summary["filtered_out"] == len(names) - len(selected),
                prefix + " regression count differs from its actual test list or minimum")
        result["passed"] = True
    except GateError as error:
        result["error"] = str(error)
    save(directory / "result.json", result)
    return result


def interrupted(number, _frame):
    raise InterruptedError(f"runner interrupted by signal {number}")


def execute(args, plan):
    require(os.environ.get("GITHUB_ACTIONS") == "true" and sys.platform == "linux",
            "execution requires an isolated Linux GitHub Actions runner; use --validate-plan locally")
    output = args.output.resolve()
    work = output / "sources"
    output.mkdir(parents=True, exist_ok=False)
    result = {"schema": "pr158-f-replication-binding-gate-v1", "passed": False, "started_utc": utc(),
              "scope": "paired passing common ownership/resource oracles and full candidate replication/cluster regression; no throughput claim",
              "feature_selection": args.features, "profile": args.profile,
              "plan": plan, "runner_sha256": digest(__file__), "runs": {}, "failures": [],
              "host": {"platform": platform.platform(), "cpu_count": os.cpu_count(),
                       "load_average": os.getloadavg(), "work_disk": shutil.disk_usage(output)._asdict()},
              "artifact_retention": {"excluded": ["sources/**", "target/**"],
                                     "included": ["elf/**"],
                                     "note": "actual frozen ELF bytes and all receipts/logs are uploaded; native evidence Git retains non-ELF bytes and exact ELF hashes"},
              "ci": {key: os.environ.get(key) for key in
                     ("GITHUB_SHA", "GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT", "GITHUB_WORKFLOW", "RUNNER_OS", "RUNNER_ARCH")}}
    save(output / "plan.json", plan)
    save(output / "result.json", result)
    signal.signal(signal.SIGTERM, interrupted)
    try:
        work.mkdir(parents=True, exist_ok=False)
        tools = output / "toolchain"
        for label, command in (("cargo", ["cargo", "+" + TOOLCHAIN, "--version"]),
                               ("rustc", ["rustc", "+" + TOOLCHAIN, "-Vv"])):
            receipt = run(command, cwd=args.repo, directory=tools / label, timeout=180)
            successful(receipt, label + " toolchain")
            version = (tools / label / "stdout.log").read_text().strip()
            require(version.startswith(label + " " + TOOLCHAIN + " "), f"wrong {label} version")
            result.setdefault("toolchain", {})[label] = version
        trees, commits, source_inputs, common_oracles = prepare_sources(args, plan, output, work)
        result["commits"] = commits
        modes = (args.profile,)
        for mode in modes:
            built_features = {}
            for role in ("parent", "candidate"):
                key = args.features + "/" + mode + "/" + role
                role_output = output / args.features / mode / role
                item = {"passed": False, "cases": []}
                result["runs"][key] = item
                try:
                    executable, artifact, env = build(args, trees[role], mode, role, output, work)
                    item["build"] = artifact
                    built_features[role] = artifact["artifact"]["features"]
                    names = list_tests(executable, trees[role], role_output / "test-list", env)
                    cases = selected_cases(plan, args.features)
                    item["actual_test_count"] = len(names)
                    require({case["name"] for case in cases} <= names,
                            "a planned oracle is absent from the actual executable")
                    for index, case in enumerate(cases):
                        directory = role_output / "cases" / f"{index:03d}"
                        item["cases"].append(run_case(args, executable, trees[role], env, case, role, directory, len(names)))
                    item["passed"] = all(case["passed"] for case in item["cases"])
                    if role == "candidate" and item["passed"]:
                        groups = [("replication::", plan["minimum_replication_tests"][args.features])]
                        if args.features == "all":
                            groups.append(("cluster::", plan["minimum_cluster_tests"]))
                        item["regressions"] = {}
                        for prefix, minimum in groups:
                            item["regressions"][prefix] = regression(args, executable, trees[role], env, names, prefix, minimum,
                                                                    role_output / (prefix[:-2] + "-regression"))
                        item["passed"] = all(row["passed"] for row in item["regressions"].values())
                    require(identity(executable) == artifact["elf"], "tested ELF changed during execution")
                    for name, expected in source_inputs[role].items():
                        require(identity(trees[role] / name) == expected, f"source changed during testing: {role}/{name}")
                    for name, expected in common_oracles.items():
                        require(identity(trees[role] / name) == expected, f"common oracle changed: {role}/{name}")
                    status = git(trees[role], ["status", "--porcelain=v1", "--untracked-files=all"], role_output / "final-clean-status")
                    require(not status, f"{role} source worktree changed during compilation or execution")
                    item["final_worktree_clean"] = True
                except Exception as error:
                    item["passed"] = False
                    item["error"] = {"error": repr(error), "traceback": traceback.format_exc()}
                if not item["passed"]:
                    result["failures"].append(key)
                save(output / "result.json", result)
                print(json.dumps({"run": key, "passed": item["passed"], "cases": len(item["cases"])}), flush=True)
            if len(built_features) == 2 and built_features["parent"] != built_features["candidate"]:
                result["failures"].append(mode + ": actual parent/candidate features differ")
            pair = {role: result["runs"][args.features + "/" + mode + "/" + role] for role in ("parent", "candidate")}
            if all(item["passed"] for item in pair.values()):
                comparison = {"passed": False}
                try:
                    metric_case = next(case["name"] for case in selected_cases(plan, args.features) if case.get("receipt_marker") == RESOURCE_MARKER)
                    metrics = {role: next(row["resource_receipt"] for row in item["cases"] if row["name"] == metric_case)
                               for role, item in pair.items()}
                    comparison = compare_resources(metrics["parent"], metrics["candidate"], plan["resource_policy"])
                except Exception as error:
                    comparison["error"] = repr(error)
                    result["failures"].append(args.features + "/" + mode + ": mechanical resource policy")
                result["resource_comparison"] = comparison
                save(output / args.features / mode / "resource-comparison.json", comparison)
        result["passed"] = not result["failures"] and len(result["runs"]) == len(modes) * 2
    except BaseException as error:
        result["failures"].append({"error": repr(error), "traceback": traceback.format_exc()})
        result["passed"] = False
    finally:
        result["ended_utc"] = utc()
        save(output / "result.json", result)
        files = {}
        for root, directories, filenames in os.walk(output):
            if Path(root) == output:
                directories[:] = [name for name in directories if name not in {"sources", "target"}]
            for filename in sorted(filenames):
                path = Path(root) / filename
                if path != output / "file-hashes.json":
                    files[str(path.relative_to(output))] = identity(path)
        save(output / "file-hashes.json", files)
    print(json.dumps({"passed": result["passed"], "runs": len(result["runs"]),
                      "failures": len(result["failures"]), "output": str(output)}), flush=True)
    return 0 if result["passed"] else 1


def parser():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--plan", type=Path, required=True)
    p.add_argument("--output", type=Path)
    p.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[3])
    p.add_argument("--profile", "--mode", choices=("debug", "optimized"), default="optimized")
    p.add_argument("--features", choices=("all", "replication"), default="all")
    p.add_argument("--jobs", type=int, default=2)
    p.add_argument("--build-timeout", type=float, default=1500)
    p.add_argument("--test-timeout", type=float, default=90)
    p.add_argument("--regression-timeout", type=float, default=600)
    p.add_argument("--validate-plan", action="store_true")
    return p


def main():
    args = parser().parse_args()
    plan = validate_plan(json.loads(args.plan.read_text()))
    require((args.features, args.profile) in {("all", "debug"), ("all", "optimized"), ("replication", "optimized")},
            "configuration is outside the frozen three-cell matrix")
    require(args.jobs > 0 and min(args.build_timeout, args.test_timeout, args.regression_timeout) > 0,
            "jobs and timeouts must be positive")
    if args.validate_plan:
        print(json.dumps({"valid": True, "cases": len(selected_cases(plan, args.features)),
                          "features": args.features, "profile": args.profile, "both_arms_expected": "pass"}))
        return 0
    require(args.output is not None, "--output is required for execution")
    args.repo = args.repo.resolve(strict=True)
    args.output = args.output.resolve()
    return execute(args, plan)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(json.dumps({"passed": False, "error": str(error)}), file=sys.stderr)
        sys.exit(1)
