#!/usr/bin/env python3
"""Local, serialized continuation of the frozen F binding correctness gate.

This is explicitly not a GitHub Actions execution. It uses already checked-out
immutable native Git worktrees and the original exact-test/resource validators.
Only build inputs are checked out and hashed; old research archives are neither
read nor copied. Actual ELFs remain in their independent local Cargo targets.
No throughput, CPU-time, RSS, PSS or latency inference is made.
"""
from __future__ import annotations

import argparse
import fcntl
import json
import os
from pathlib import Path
import platform
import signal
import subprocess
import sys
import traceback

import run_gate as gate

sys.dont_write_bytecode = True
CPU_SET = {6, 7, 8}
SOURCE_ROOTS = ("src/", "crates/", "tests/", "examples/", ".cargo/")
SOURCE_FILES = {"Cargo.toml", "Cargo.lock", "rust-toolchain", "rust-toolchain.toml"}


def git(source, *arguments):
    return subprocess.check_output(["git", "-C", str(source), *arguments], text=True).strip()


def source_receipt(source, expected):
    gate.require(git(source, "rev-parse", "HEAD") == expected, "worktree HEAD differs from the frozen plan")
    gate.require(not git(source, "status", "--porcelain=v1", "--untracked-files=all"), "source worktree is not clean")
    names = git(source, "ls-tree", "-r", "--name-only", "HEAD").splitlines()
    selected = [name for name in names if name.startswith(SOURCE_ROOTS) or name in SOURCE_FILES]
    manifest = json.loads((source / gate.MANIFEST).read_text())["files"]
    inputs = {}
    for name in selected:
        path = source / name
        gate.require(path.is_file() and not path.is_symlink(), "missing or linked local build input: " + name)
        measured = gate.identity(path)
        gate.require(measured == manifest.get(name), "build input differs from committed manifest: " + name)
        inputs[name] = measured
    gate.require(inputs and "Cargo.toml" in inputs, "no local build input inventory")
    return {"commit": expected, "tree": git(source, "rev-parse", "HEAD^{tree}"),
            "manifest": gate.identity(source / gate.MANIFEST), "inputs": inputs,
            "scope": "src/crates/tests/examples/.cargo and root Cargo/toolchain files; no historical evidence blobs"}


def build(args, source, role, env):
    directory = args.output / role / "build"
    target = args.output / "target" / role
    gate.require(not target.exists(), "each arm requires a fresh independent target")
    feature_args = ["--all-features"] if args.features == "all" else ["--no-default-features", "--features", "replication"]
    command = [str(args.toolchain_bin / "cargo"), "test", "-p", gate.PACKAGE, "--lib", *feature_args,
               "--no-run", "--locked", "--message-format=json", "--verbose", "--target-dir", str(target)]
    if args.profile == "optimized":
        command.append("--release")
    receipt = gate.run(command, cwd=source, directory=directory, timeout=args.build_timeout, env=env)
    gate.successful(receipt, role + " compilation")
    script_lines = []
    artifact, workspace = gate.cargo_artifact(directory / "stdout.log", source, script_lines)
    gate.save(directory / "cargo-script-lines.json", script_lines)
    profile = artifact["profile"]
    debug = args.profile == "debug"
    gate.require(str(profile["opt_level"]) == ("0" if debug else "3") and profile["debuginfo"] == 0
                 and profile["debug_assertions"] == debug and profile["overflow_checks"] == debug,
                 "actual Cargo profile differs from the frozen profile")
    compiler = gate.rustc_receipt(directory / "stderr.log", args.profile)
    expected_features = gate.expected_service_features(source, args.features)
    gate.require(compiler["features"] == sorted(artifact["features"]) == expected_features,
                 "actual rustc/Cargo features differ from the frozen feature closure")
    executable = Path(artifact["executable"]).resolve()
    gate.require(executable.is_relative_to(target.resolve()), "actual libtest ELF is outside its independent target")
    with executable.open("rb") as stream:
        gate.require(stream.read(4) == b"\x7fELF", "actual artifact is not a Linux ELF")
    result = {"artifact": artifact, "rustc": compiler, "workspace_compiled_count": len(workspace),
              "executable": str(executable), "elf": gate.identity(executable),
              "independent_target_initially_absent": True,
              "retention": "actual ELF remains at executable path; no additional copy or archive"}
    gate.save(directory / "artifact.json", result)
    return executable, result


def run_arm(args, plan, source, role, env, source_before):
    item = {"passed": False, "exact_passed": 0, "exact_total": 0, "failed_cases": [], "regressions": {}}
    resource = None
    try:
        executable, artifact = build(args, source, role, env)
        item["build"] = {key: artifact[key] for key in ("executable", "elf", "workspace_compiled_count")}
        item["features"] = artifact["artifact"]["features"]
        item["profile"] = artifact["artifact"]["profile"]
        names = gate.list_tests(executable, source, args.output / role / "test-list", env)
        item["actual_test_count"] = len(names)
        cases = gate.selected_cases(plan, args.features)
        gate.require({case["name"] for case in cases} <= names, "one or more exact common oracles is absent")
        for index, case in enumerate(cases):
            directory = args.output / role / "cases" / f"{index:03d}"
            row = gate.run_case(args, executable, source, env, case, role, directory, len(names))
            item["exact_total"] += 1
            item["exact_passed"] += int(row["passed"])
            if not row["passed"]:
                item["failed_cases"].append({"name": case["name"], "result": str(directory / "result.json")})
            if case.get("receipt_marker") == gate.RESOURCE_MARKER:
                resource = row.get("resource_receipt")
        if role == "candidate" and not item["failed_cases"]:
            groups = [("replication::", plan["minimum_replication_tests"][args.features])]
            if args.features == "all":
                groups.append(("cluster::", plan["minimum_cluster_tests"]))
            for prefix, minimum in groups:
                directory = args.output / role / (prefix[:-2] + "-regression")
                row = gate.regression(args, executable, source, env, names, prefix, minimum, directory)
                item["regressions"][prefix] = {"passed": row["passed"], "selected": len(row["selected_tests"]),
                                             "summary": row.get("summary"), "result": str(directory / "result.json")}
        gate.require(source_receipt(source, plan[role]) == source_before, "source changed during the local gate")
        gate.require(gate.identity(executable) == artifact["elf"], "tested ELF changed during execution")
        item["passed"] = not item["failed_cases"] and all(row["passed"] for row in item["regressions"].values())
    except Exception as error:
        item["error"] = {"error": repr(error), "traceback": traceback.format_exc()}
    gate.save(args.output / role / "result.json", item)
    print(json.dumps({"role": role, "passed": item["passed"], "exact_passed": item["exact_passed"],
                      "exact_total": item["exact_total"]}), flush=True)
    return item, resource


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--plan", type=Path, default=Path(__file__).with_name("plan.json"))
    parser.add_argument("--parent-source", type=Path, required=True)
    parser.add_argument("--candidate-source", type=Path, required=True)
    parser.add_argument("--toolchain-bin", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--features", choices=("all", "replication"), default="all")
    parser.add_argument("--profile", choices=("debug", "optimized"), default="debug")
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--build-timeout", type=float, default=1500)
    parser.add_argument("--test-timeout", type=float, default=90)
    parser.add_argument("--regression-timeout", type=float, default=600)
    parser.add_argument("--lock-file", type=Path, default=Path("/workspace/scratch/nazo-state-pr158-heavy.lock"))
    parser.add_argument("--lock-inode", type=int, default=265119)
    args = parser.parse_args()
    plan = gate.validate_plan(json.loads(args.plan.read_text()))
    gate.require(args.jobs in (1, 2) and min(args.build_timeout, args.test_timeout, args.regression_timeout) > 0,
                 "jobs must be 1 or 2 and timeouts must be positive")
    for name in ("parent_source", "candidate_source", "toolchain_bin", "output"):
        setattr(args, name, getattr(args, name).resolve())
    sources = {"parent": args.parent_source, "candidate": args.candidate_source}
    gate.require(not any(args.output.is_relative_to(source) for source in sources.values()), "results must be outside both source worktrees")
    args.output.mkdir(parents=True, exist_ok=False)
    result = {"schema": "pr158-follower-binding-local-v1", "passed": False, "environment": "local-linux",
              "started_utc": gate.utc(), "features": args.features, "profile": args.profile, "plan": plan,
              "scope": "scoped correctness and allocator/layout receipts; no performance claim and no CI impersonation",
              "tools": {"local_runner": gate.identity(__file__), "frozen_gate": gate.identity(gate.__file__)},
              "host": {"platform": platform.platform(), "cpu_count": os.cpu_count()}, "runs": {}, "failures": []}
    gate.save(args.output / "result.json", result)
    lock = None
    signal.signal(signal.SIGTERM, gate.interrupted)
    try:
        gate.require(sys.platform == "linux" and os.environ.get("GITHUB_ACTIONS") != "true", "local runner requires an honestly identified non-CI Linux environment")
        lock = args.lock_file.open("r+")
        gate.require(os.fstat(lock.fileno()).st_ino == args.lock_inode, "shared lock inode changed")
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        gate.require(CPU_SET <= os.sched_getaffinity(0), "reserved CPUs 6-8 are unavailable")
        os.sched_setaffinity(0, CPU_SET)
        result["host"].update({"affinity": sorted(os.sched_getaffinity(0)), "lock": str(args.lock_file), "lock_inode": args.lock_inode})
        env, selected_env = gate.build_environment(args.profile, args.jobs)
        env["PATH"] = str(args.toolchain_bin) + os.pathsep + env.get("PATH", "")
        gate.save(args.output / "build-environment.json", selected_env)
        for tool, options in (("cargo", ["--version"]), ("rustc", ["-Vv"])):
            directory = args.output / "toolchain" / tool
            row = gate.run([str(args.toolchain_bin / tool), *options], cwd=args.parent_source, directory=directory, timeout=30, env=env)
            gate.successful(row, tool + " identity")
            value = (directory / "stdout.log").read_text().strip()
            gate.require(value.startswith(tool + " " + gate.TOOLCHAIN + " "), "wrong local " + tool + " version")
            result.setdefault("toolchain", {})[tool] = value
        before = {role: source_receipt(source, plan[role]) for role, source in sources.items()}
        for role, receipt in before.items():
            gate.save(args.output / "sources" / (role + ".json"), receipt)
        for name in plan["oracle_files"]:
            gate.require(before["parent"]["inputs"].get(name) == before["candidate"]["inputs"].get(name)
                         and name in before["parent"]["inputs"], "common immutable oracle files differ: " + name)
        all_names = set(before["parent"]["inputs"]) | set(before["candidate"]["inputs"])
        delta = sorted(name for name in all_names if before["parent"]["inputs"].get(name) != before["candidate"]["inputs"].get(name))
        gate.require(delta == sorted(plan["production_delta"]), "local build inputs exceed the declared product delta")
        full_delta = set(git(args.parent_source, "diff", "--name-only", plan["parent"], plan["candidate"]).splitlines())
        gate.require(full_delta <= set(plan["production_delta"]) | {gate.MANIFEST}, "immutable pair contains undeclared non-manifest changes")
        result["source_counts"] = {role: len(receipt["inputs"]) for role, receipt in before.items()}
        metrics = {}
        for role, source in sources.items():
            result["runs"][role], metrics[role] = run_arm(args, plan, source, role, env, before[role])
            gate.save(args.output / "result.json", result)
        if all(row["passed"] for row in result["runs"].values()):
            comparison = gate.compare_resources(metrics["parent"], metrics["candidate"], plan["resource_policy"])
            gate.save(args.output / "resource-comparison.json", comparison)
            result["resource_policy_passed"] = comparison["passed"]
            gate.require(args.lock_file.stat().st_ino == os.fstat(lock.fileno()).st_ino == args.lock_inode,
                         "shared lock path was replaced during execution")
            result["passed"] = True
        else:
            result["failures"].append("one or more local source arms failed")
    except BaseException as error:
        result["failures"].append({"error": repr(error), "traceback": traceback.format_exc()})
        result["passed"] = False
    finally:
        if lock is not None:
            lock.close()
        result["ended_utc"] = gate.utc()
        gate.save(args.output / "result.json", result)
    print(json.dumps({"passed": result["passed"], "output": str(args.output), "failures": len(result["failures"])}), flush=True)
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
