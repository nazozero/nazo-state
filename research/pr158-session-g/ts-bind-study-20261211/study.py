#!/usr/bin/env python3
"""Exact-source, default-release private TS binding lifecycle/resource gate.

No elapsed-time, all-thread allocation or end-to-end performance acceptance is
claimed by this runner. Each test uses its own process and the raw ELF is kept.
"""
import argparse
import ast
import datetime as dt
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time
import traceback

BASE = "7b434a55b2d6718453ed5857234efed7c9eda8cb"
CANDIDATE = "fe94110dc9c9d8787d659b61307629c4955f02a9"
COMMON = "crates/nazo-state-server/src/timeseries_cluster/bind_tests.rs"
CONTRACT = "crates/nazo-state-server/src/timeseries_cluster/binding_contract_tests.rs"
PREFIX = "research/pr158-session-g/ts-bind-20261211/"
PROFILES = {
    "timeseries-only": "timeseries",
    "full-service": "lua,json,search,replication,cluster,sentinel,vector,timeseries,probabilistic",
}
RESOURCE = "report_actual_layout_bind_and_first_dispatch_resources"


def utc():
    return dt.datetime.now(dt.timezone.utc).isoformat()


def write(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, sort_keys=True, indent=2) + "\n")


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as inp:
        for block in iter(lambda: inp.read(1024 * 1024), b""):
            h.update(block)
    return {"bytes": path.stat().st_size, "sha256": h.hexdigest()}


def git(repo, *args):
    return subprocess.check_output(["git", "-C", str(repo), *args], text=True).strip()


def tests(text, module):
    return [f"timeseries_cluster::{module}::{name}" for name in
            re.findall(r"#\[test\]\s*fn ([a-z_0-9]+)\(", text)]


def source_receipt(root):
    if git(root, "status", "--porcelain=v1", "--untracked-files=all"):
        raise AssertionError("Original source must be clean before test-only overlay")
    values = []
    raw = subprocess.check_output(["git", "-C", str(root), "ls-files", "-s", "-z"])
    for entry in raw.split(b"\0"):
        if not entry:
            continue
        mode_blob, name = entry.split(b"\t", 1)
        mode, blob, stage = mode_blob.decode().split()
        path = root / os.fsdecode(name)
        if mode not in ("100644", "100755") or stage != "0" or not path.is_file() or path.is_symlink():
            raise AssertionError(f"Unexpected source kind: {path}")
        body = path.read_bytes()
        actual = hashlib.sha1(b"blob " + str(len(body)).encode() + b"\0" + body).hexdigest()
        if actual != blob:
            raise AssertionError(f"Source not equal to Git: {path}")
        values.append({"path": str(path.relative_to(root)), "mode": mode, "git_blob": blob,
                       "bytes": len(body), "sha256": hashlib.sha256(body).hexdigest()})
    return {"sha": git(root, "rev-parse", "HEAD"), "tree": git(root, "rev-parse", "HEAD^{tree}"),
            "clean": True, "path": str(root), "files": values}


def source_state(root):
    names = set()
    for args in (("ls-files", "-z"), ("ls-files", "--others", "--exclude-standard", "-z")):
        raw = subprocess.check_output(["git", "-C", str(root), *args])
        names.update(os.fsdecode(x) for x in raw.split(b"\0") if x)
    files = [{"path": name, **digest(root / name)} for name in sorted(names)]
    return {"sha": git(root, "rev-parse", "HEAD"),
            "status": git(root, "status", "--porcelain=v1", "--untracked-files=all"),
            "files": files}


def command(argv, cwd, env, folder, timeout):
    folder.mkdir(parents=True, exist_ok=False)
    before = time.monotonic()
    record = {"argv": [str(x) for x in argv], "cwd": str(cwd), "started_at": utc(),
              "timeout_seconds": timeout, "environment": {k: v for k, v in env.items()
                  if k.startswith(("CARGO_PROFILE_", "CARGO_BUILD_")) or k in (
                      "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_TARGET_DIR", "RUSTC_WORKSPACE_WRAPPER", "RUSTC")}}
    write(folder / "command.json", record)
    try:
        with (folder / "stdout.log").open("wb") as stdout, (folder / "stderr.log").open("wb") as stderr:
            result = subprocess.run(argv, cwd=cwd, env=env, stdout=stdout, stderr=stderr, timeout=timeout)
        record["exit_code"] = result.returncode
    except subprocess.TimeoutExpired:
        record["timed_out"] = True
        raise
    finally:
        record.update(ended_at=utc(), wall_seconds=time.monotonic() - before)
        write(folder / "completion.json", record)
    if result.returncode:
        raise AssertionError(f"Command failed ({result.returncode}): {folder}")
    return (folder / "stdout.log").read_text(errors="replace")


def actual_compiler(receipts, executable, expected_rustc, features):
    candidates = []
    for file in sorted(receipts.glob("*.json")):
        value = json.loads(file.read_text())
        argv = value["argv"]
        if "--crate-name" in argv and argv[argv.index("--crate-name") + 1] == "nazo_state_server" and "--test" in argv:
            candidates.append((file, value))
    if len(candidates) != 1:
        raise AssertionError(f"Need one actual service test rustc invocation, got {len(candidates)}")
    file, value = candidates[0]
    argv = value["argv"]
    if Path(argv[0]).resolve() != Path(expected_rustc).resolve():
        raise AssertionError("Actual compiler differs from pinned rustup 1.100.0 path")
    opts = [argv[i + 1] for i, x in enumerate(argv[:-1]) if x == "-C"]
    effective = dict(x.split("=", 1) for x in opts if "=" in x)
    expected = {"opt-level": "3", "lto": "thin", "codegen-units": "1", "debuginfo": "1"}
    if any(effective.get(k) != v for k, v in expected.items()):
        raise AssertionError(f"Actual effective rustc profile differs: {effective}")
    cfg = [argv[i + 1] for i, x in enumerate(argv[:-1]) if x == "--cfg"]
    observed_features = {json.loads(x[len("feature="):]) for x in cfg if x.startswith("feature=")}
    if observed_features != set(features.split(",")):
        raise AssertionError(f"Actual service features differ: {sorted(observed_features)}")
    return {"receipt": file.name, "receipt_sha256": digest(file)["sha256"],
            "actual_codegen_options": opts, "actual_cfg": cfg,
            "executable": str(executable)}


def resource(text):
    layout = re.search(r"TS_BIND_LAYOUT coordinator=(\d+) parent_model=(\d+) waiters=(\d+) alignment=(\d+) source_offset=(\d+) queue_offset=(\d+) bytes_offset=(\d+)", text)
    alloc = re.search(r"TS_BIND_ALLOCATION_SCOPE caller_thread_only \[calls,requested_bytes,dealloc_calls,realloc_calls\] bind=(\[[0-9, ]+\]) first_dispatch=(\[[0-9, ]+\]) warm_dispatch=(\[[0-9, ]+\])", text)
    if layout is None or alloc is None:
        raise AssertionError("Actual layout/allocation receipt missing")
    result = dict(zip(("coordinator", "parent_model", "waiters", "alignment", "source_offset", "queue_offset", "bytes_offset"), map(int, layout.groups())))
    result["caller_thread_allocations"] = dict(zip(("bind", "first_dispatch", "warm_dispatch"), map(ast.literal_eval, alloc.groups())))
    return result


def compare(a, b):
    checks = {
        "parent_model_matches_actual_parent": a["coordinator"] == a["parent_model"],
        "coordinator_size_no_growth": b["coordinator"] <= a["coordinator"],
        "waiters_size_unchanged": a["waiters"] == b["waiters"],
        "coordinator_alignment_unchanged": a["alignment"] == b["alignment"],
    }
    x, y = a["caller_thread_allocations"], b["caller_thread_allocations"]
    checks.update(
        bind_one_fewer_call=y["bind"][0] == x["bind"][0] - 1,
        bind_fewer_requested_bytes=y["bind"][1] < x["bind"][1],
        first_dispatch_calls_no_increase=y["first_dispatch"][0] <= x["first_dispatch"][0],
        bind_and_first_requested_bytes_no_increase=y["bind"][1] + y["first_dispatch"][1] <= x["bind"][1] + x["first_dispatch"][1],
        warm_dispatch_calls_no_increase=y["warm_dispatch"][0] <= x["warm_dispatch"][0],
        warm_dispatch_requested_bytes_no_increase=y["warm_dispatch"][1] <= x["warm_dispatch"][1],
    )
    return checks


def run(args):
    repo, out = args.repo.resolve(), args.output.resolve()
    if out.exists() or out.is_relative_to(repo):
        raise AssertionError("Use a new external output directory")
    out.mkdir(parents=True)
    state = {"schema": "session-g.ts-bind.default-release-study.v1", "started_at": utc(),
             "baseline": BASE, "candidate": CANDIDATE, "features": PROFILES[args.profile],
             "profile": args.profile, "state": "prepared", "arms": {}, "tests_passed": 0,
             "scope": "test-only source overlay, lifecycle and caller-thread resource comparison; no throughput/P99/all-thread acceptance"}
    write(out / "state.json", state)
    try:
        if git(repo, "status", "--porcelain=v1", "--untracked-files=all"):
            raise AssertionError("Require clean committed study checkout")
        env = os.environ.copy()
        overrides = {k: v for k, v in env.items() if k.startswith("CARGO_PROFILE_") or k in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER")}
        if overrides:
            raise AssertionError(f"Undeclared compiler/profile overrides: {sorted(overrides)}")
        state["study_sha"] = git(repo, "rev-parse", "HEAD")
        state["toolchain"] = subprocess.check_output(["rustc", "+1.100.0", "-vV"], text=True)
        expected_rustc = subprocess.check_output(["rustup", "which", "--toolchain", "1.100.0", "rustc"], text=True).strip()
        state["expected_rustc"] = {"path": expected_rustc, **digest(Path(expected_rustc))}
        state["logical_runner"] = {k: env.get(k) for k in ("GITHUB_RUN_ID", "GITHUB_RUN_ATTEMPT", "RUNNER_NAME", "RUNNER_OS", "RUNNER_ARCH")}
        state["physical_host_exclusivity_claimed"] = False
        state["affinity"] = sorted(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else None
        state["kernel"] = list(os.uname())
        (out / "cpuinfo.txt").write_bytes(Path("/proc/cpuinfo").read_bytes())
        (out / "meminfo.before.txt").write_bytes(Path("/proc/meminfo").read_bytes())
        for sha in (BASE, CANDIDATE):
            command(["git", "fetch", "--no-tags", "origin", sha], repo, env, out / ("fetch-" + sha[:8]), 180)
        if git(repo, "rev-parse", CANDIDATE + "^") != BASE:
            raise AssertionError("Candidate must retain frozen direct parent")
        work = out.parent / ("ts-bind-work-" + args.profile)
        if work.exists():
            raise AssertionError("Refusing existing work root")
        work.mkdir()
        active, fixture, target = work / "source", work / "fixtures", work / "target"
        command(["git", "worktree", "add", "--detach", str(fixture), CANDIDATE], repo, env, out / "fixture-checkout", 180)
        source = source_receipt(fixture)
        write(out / "fixture-source.json", source)
        common = tests((fixture / COMMON).read_text(), "bind_tests")
        extra = tests((fixture / CONTRACT).read_text(), "binding_contract_tests")
        witness = tests((fixture / (PREFIX + "parent_alias_counterexample.rs")).read_text(), "parent_alias_counterexample")
        if (len(common), len(extra), len(witness)) != (9, 2, 1):
            raise AssertionError("Frozen common/private test roster changed")
        wrapper = work / "rustc-receipt"
        shutil.copyfile(Path(__file__).with_name("rustc_receipt.py"), wrapper)
        wrapper.chmod(0o755)
        state["instrumentation_wrapper"] = digest(wrapper)
        state["test_roster"] = {"common": common, "candidate_private": extra, "parent_witness": witness}
        for arm, sha in (("parent", BASE), ("candidate", CANDIDATE)):
            folder = out / arm
            folder.mkdir()
            command(["git", "worktree", "add", "--detach", str(active), sha], repo, env, folder / "checkout", 180)
            write(folder / "original-source.json", source_receipt(active))
            command(["python3", "tools/source_manifest.py", "check"], active, env, folder / "original-manifest-check", 180)
            if arm == "parent":
                command(["python3", str(fixture / (PREFIX + "prepare_parent_tests.py")), "--parent", str(active), "--candidate", str(fixture), "--candidate-sha", CANDIDATE, "--receipt", str(folder / "test-overlay.json")], repo, env, folder / "prepare-overlay", 180)
            before_build = source_state(active)
            write(folder / "source-before-build.json", before_build)
            receipts = folder / "rustc-argv"
            build_env = env | {"CARGO_TARGET_DIR": str(target), "RUSTC_WORKSPACE_WRAPPER": str(wrapper), "G_RUSTC_RECEIPTS": str(receipts)}
            argv = ["cargo", "+1.100.0", "test", "--release", "--locked", "-p", "nazo-state-server", "--lib", "--no-default-features", "--features", PROFILES[args.profile], "--no-run", "--message-format=json-render-diagnostics", "-j", "2"]
            output = command(argv, active, build_env, folder / "build", 3600)
            messages = [json.loads(line) for line in output.splitlines() if line.startswith("{")]
            artifacts = [v for v in messages if v.get("reason") == "compiler-artifact" and v.get("target", {}).get("name") == "nazo_state_server" and v.get("executable") and v.get("profile", {}).get("test")]
            if len(artifacts) != 1:
                raise AssertionError("Need exactly one Cargo-reported service test executable")
            executable = Path(artifacts[0]["executable"])
            with executable.open("rb") as inp:
                if inp.read(4) != b"\x7fELF":
                    raise AssertionError("Test executable is not actual ELF")
            receipt = digest(executable)
            saved = out / "elf" / receipt["sha256"]
            saved.parent.mkdir(exist_ok=True)
            if not saved.exists():
                shutil.copyfile(executable, saved)
            if digest(saved) != receipt:
                raise AssertionError("Saved actual ELF changed")
            receipt.update(cargo_artifact=artifacts[0], compiler=actual_compiler(receipts, executable, expected_rustc, PROFILES[args.profile]), retained_body=str(saved.relative_to(out)))
            write(folder / "elf.json", receipt)
            available = command([str(executable), "--list", "--format", "terse"], active, env, folder / "list-tests", 90)
            roster = common + (witness if arm == "parent" else extra)
            for index, name in enumerate(roster):
                if name + ": test" not in available.splitlines():
                    raise AssertionError(f"Compiled test missing: {name}")
                text = command([str(executable), "--exact", name, "--nocapture", "--test-threads=1"], active, env, folder / (f"test-{index:02d}-" + name.rsplit("::", 1)[1]), 90)
                if "test result: ok. 1 passed; 0 failed;" not in text:
                    raise AssertionError(f"Expected exactly one passing test: {name}")
                state["tests_passed"] += 1
                if name.endswith("::" + RESOURCE):
                    state["arms"][arm] = resource(text)
                write(out / "state.json", state)
            after_tests = source_state(active)
            write(folder / "source-after-tests.json", after_tests)
            if before_build != after_tests:
                raise AssertionError("Source changed during build or lifecycle/resource tests")
            # Keep source outside artifact. Record the intentional path move; no
            # fabricated clean receipt is made for the parent's test overlay.
            moved_source = work / ("finished-source-" + arm)
            command(["git", "worktree", "move", str(active), str(moved_source)], repo, env, folder / "move-source", 180)
            moved_target = work / ("finished-target-" + arm)
            target.rename(moved_target)
            write(folder / "relocation.json", {"source_before": str(active), "source_after": str(moved_source), "target_before": str(target), "target_after": str(moved_target), "reason": "same absolute source and target path for the next exact arm"})
        gates = compare(state["arms"]["parent"], state["arms"]["candidate"])
        state["resource_gates"] = gates
        state["state"] = "passed_declared_scope" if all(gates.values()) else "resource_gate_failed"
        state["ended_at"] = utc()
        write(out / "state.json", state)
        if not all(gates.values()):
            raise AssertionError("Frozen caller-thread resource gate failed")
    except BaseException as error:
        state.update(state="failed", error=repr(error), ended_at=utc())
        write(out / "state.json", state)
        (out / "failure.log").write_text(traceback.format_exc())
        raise
    finally:
        inventory = [{"path": str(p.relative_to(out)), **digest(p)} for p in sorted(out.rglob("*")) if p.is_file() and p.name != "inventory.json"]
        write(out / "inventory.json", inventory)
    print(json.dumps({"state": state["state"], "profile": args.profile, "tests_passed": state["tests_passed"], "resource_gates": state["resource_gates"]}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--profile", choices=PROFILES, required=True)
    run(parser.parse_args())
