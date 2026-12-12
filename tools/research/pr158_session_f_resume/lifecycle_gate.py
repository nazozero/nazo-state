#!/usr/bin/env python3
"""Execute frozen local F lifecycle cases; retain actual Cargo/ELF receipts."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import sys
import tomllib


def feature_closure(source, selection):
    declared = tomllib.loads((source / "crates/nazo-state-server/Cargo.toml").read_text())["features"]
    if selection == "all":
        return sorted(declared)
    pending, selected = [selection], set()
    while pending:
        name = pending.pop()
        if name in selected:
            continue
        if name not in declared:
            raise ValueError("unknown service feature: " + name)
        selected.add(name)
        pending.extend(value for value in declared[name] if value in declared)
    return sorted(selected)


def build(args, source, env, gate):
    directory = args.output / "build"
    target = args.output / "target"
    gate.require(not target.exists(), "target must be fresh")
    feature_args = ["--all-features"] if args.features == "all" else ["--no-default-features", "--features", args.features]
    command = [str(args.toolchain_bin / "cargo"), "test", "-p", gate.PACKAGE, "--lib", *feature_args,
               "--no-run", "--locked", "--message-format=json", "--verbose", "--target-dir", str(target)]
    if args.profile == "optimized":
        command.append("--release")
    receipt = gate.run(command, cwd=source, directory=directory, timeout=1500, env=env)
    gate.successful(receipt, "lifecycle compilation")
    script_lines = []
    artifact, workspace = gate.cargo_artifact(directory / "stdout.log", source, script_lines)
    gate.save(directory / "cargo-script-lines.json", script_lines)
    profile = artifact["profile"]
    debug = args.profile == "debug"
    gate.require(str(profile["opt_level"]) == ("0" if debug else "3") and profile["debuginfo"] == 0
                 and profile["debug_assertions"] == debug and profile["overflow_checks"] == debug,
                 "unexpected actual Cargo profile")
    compiler = gate.rustc_receipt(directory / "stderr.log", args.profile)
    gate.require(compiler["features"] == sorted(artifact["features"]) == feature_closure(source, args.features),
                 "actual feature closure differs from requested features")
    executable = Path(artifact["executable"]).resolve()
    gate.require(executable.is_relative_to(target.resolve()), "ELF outside independent target")
    with executable.open("rb") as stream:
        gate.require(stream.read(4) == b"\x7fELF", "not an actual Linux ELF")
    result = {"artifact": artifact, "rustc": compiler, "workspace_compiled_count": len(workspace),
              "executable": str(executable), "elf": gate.identity(executable),
              "independent_target_initially_absent": True}
    gate.save(directory / "artifact.json", result)
    return executable, result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--helpers", type=Path, required=True)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--plan", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--toolchain-bin", type=Path, required=True)
    args = parser.parse_args()
    sys.path.insert(0, str(args.helpers.resolve()))
    import run_gate as gate
    import run_local as local

    for key in ("source", "output", "toolchain_bin", "plan"):
        setattr(args, key, getattr(args, key).resolve())
    plan = json.loads(args.plan.read_text())
    args.features, args.profile = plan["features"], plan["profile"]
    gate.require(args.profile in ("debug", "optimized"), "unknown profile")
    gate.require(plan["cases"] and len({case["name"] for case in plan["cases"]}) == len(plan["cases"]),
                 "no cases or duplicate exact case")
    args.regression_timeout = 600
    lock = open("/workspace/scratch/nazo-state-pr158-heavy.lock", "r+")
    gate.require(os.fstat(lock.fileno()).st_ino == 265119, "shared lock inode changed")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        print("LIFECYCLE_DEFERRED shared heavy lock busy", flush=True)
        return 75
    os.sched_setaffinity(0, {6, 7, 8})
    args.output.mkdir(parents=True, exist_ok=False)
    env, configured = gate.build_environment(args.profile, 2)
    env["PATH"] = str(args.toolchain_bin) + os.pathsep + env.get("PATH", "")
    result = {"schema": "pr158-f-lifecycle-local-v1", "passed": False, "plan": plan,
              "started_utc": gate.utc(), "environment": configured, "cases": [], "regressions": []}
    gate.save(args.output / "result.json", result)
    try:
        before = local.source_receipt(args.source, plan["source"])
        gate.save(args.output / "source.json", before)
        executable, artifact = build(args, args.source, env, gate)
        result["build"] = artifact
        names = gate.list_tests(executable, args.source, args.output / "list", env)
        gate.require({case["name"] for case in plan["cases"]} <= names, "missing exact lifecycle case")
        for index, case in enumerate(plan["cases"]):
            directory = args.output / "cases" / f"{index:03d}"
            command = [str(executable), case["name"], "--exact", "--nocapture", "--test-threads=1", "--color=never"]
            receipt = gate.run(command, cwd=args.source, directory=directory, timeout=90, env=env)
            stdout, stderr = ((directory / name).read_text() for name in ("stdout.log", "stderr.log"))
            negative = bool(case.get("negative_marker"))
            summary = gate.summaries(stdout)
            expected = {"status": "FAILED" if negative else "ok", "passed": 0 if negative else 1,
                        "failed": 1 if negative else 0, "ignored": 0, "measured": 0, "filtered_out": len(names) - 1}
            matched = (receipt.get("returncode") == (101 if negative else 0)
                       and not receipt.get("timed_out") and not receipt.get("cleanup_error")
                       and summary == expected
                       and (not negative or case["negative_marker"] in stderr))
            result["cases"].append({"name": case["name"], "command": receipt, "summary": summary,
                                    "expected_negative": negative, "matched_expected": matched})
            gate.save(args.output / "result.json", result)
            print(json.dumps({"name": case["name"], "matched_expected": matched}), flush=True)
        if all(case["matched_expected"] for case in result["cases"]):
            for prefix in plan.get("regressions", []):
                row = gate.regression(args, executable, args.source, env, names, prefix, 1,
                                      args.output / (prefix.replace("::", "-") + "regression"))
                result["regressions"].append({"prefix": prefix, "passed": row["passed"],
                                              "summary": row.get("summary")})
        gate.require(local.source_receipt(args.source, plan["source"]) == before, "source changed")
        gate.require(gate.identity(executable) == artifact["elf"], "ELF changed")
        result["passed"] = (len(result["cases"]) == len(plan["cases"])
                            and all(row["matched_expected"] for row in result["cases"])
                            and len(result["regressions"]) == len(plan.get("regressions", []))
                            and all(row["passed"] for row in result["regressions"]))
    except Exception as error:
        result["error"] = repr(error)
    finally:
        result["ended_utc"] = gate.utc()
        gate.save(args.output / "result.json", result)
        lock.close()
    print(json.dumps({"passed": result["passed"], "output": str(args.output), "error": result.get("error")}), flush=True)
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
