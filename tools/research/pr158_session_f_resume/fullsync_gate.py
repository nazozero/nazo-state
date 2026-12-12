#!/usr/bin/env python3
"""Local FULLRESYNC pair; reuse already reviewed build and libtest validators."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import sys


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--helpers", type=Path, required=True)
    parser.add_argument("--parent-source", type=Path, required=True)
    parser.add_argument("--candidate-source", type=Path, required=True)
    parser.add_argument("--toolchain-bin", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--features", choices=("all", "replication"), required=True)
    parser.add_argument("--profile", choices=("debug", "optimized"), default="debug")
    parser.add_argument("--roles", choices=("parent", "candidate"), nargs="+", default=["parent", "candidate"])
    args = parser.parse_args()
    sys.path.insert(0, str(args.helpers.resolve()))
    import run_gate as gate
    import run_local as local

    for key in ("parent_source", "candidate_source", "toolchain_bin", "output"):
        setattr(args, key, getattr(args, key).resolve())
    args.jobs, args.build_timeout, args.test_timeout, args.regression_timeout = 2, 1500, 60, 600
    lock = open("/workspace/scratch/nazo-state-pr158-heavy.lock", "r+")
    gate.require(os.fstat(lock.fileno()).st_ino == 265119, "shared lock inode changed")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        print("FULLSYNC_DEFERRED shared heavy lock busy", flush=True)
        return 75
    os.sched_setaffinity(0, {6, 7, 8})
    args.output.mkdir(parents=True, exist_ok=False)
    env, configured = gate.build_environment(args.profile, args.jobs)
    env["PATH"] = str(args.toolchain_bin) + os.pathsep + env.get("PATH", "")
    expected = {
        "parent": "aca6bdb53ac2167894e7fb37ccae42582c77e28b",
        "candidate": "87d8f43210c72ba2df48f388221360455f16ebe1",
    }
    result = {"schema": "pr158-f-fullsync-local-v1", "passed": False,
              "started_utc": gate.utc(), "sources": expected, "runs": {},
              "features": args.features, "profile": args.profile, "requested_roles": args.roles,
              "environment": configured, "scope": "real TCP/RDB and production FINISHING/resume gates; no permanent STOPPED or public serve/Native reopen claim"}
    gate.save(args.output / "result.json", result)
    prefix = "replication::follower::tests::fullsync_admission_tests::"
    tests = [prefix + "fullsync_body_after_finishing_gate_is_rejected",
             prefix + "fullsync_body_after_failed_shutdown_resume_is_applied"]
    try:
        for role, source in (("parent", args.parent_source), ("candidate", args.candidate_source)):
            if role not in args.roles:
                continue
            before = local.source_receipt(source, expected[role])
            gate.save(args.output / role / "source.json", before)
            executable, artifact = local.build(args, source, role, env)
            names = gate.list_tests(executable, source, args.output / role / "list", env)
            gate.require(set(tests) <= names, "missing exact FULLRESYNC oracle")
            arm = {"build": artifact, "cases": [], "regressions": [], "expected_results": True}
            result["runs"][role] = arm
            for index, name in enumerate(tests):
                directory = args.output / role / f"case-{index}"
                command = [str(executable), name, "--exact", "--nocapture", "--test-threads=1", "--color=never"]
                receipt = gate.run(command, cwd=source, directory=directory, timeout=60, env=env)
                stdout = (directory / "stdout.log").read_text()
                stderr = (directory / "stderr.log").read_text()
                negative = role == "parent" and index == 0
                summary = gate.summaries(stdout)
                expected_summary = {"status": "FAILED" if negative else "ok", "passed": 0 if negative else 1,
                                    "failed": 1 if negative else 0, "ignored": 0, "measured": 0,
                                    "filtered_out": len(names) - 1}
                matched = (receipt.get("returncode") == (101 if negative else 0)
                           and not receipt.get("timed_out") and not receipt.get("cleanup_error")
                           and summary == expected_summary
                           and (not negative or "F_FULLSYNC_FINISHING_ADMISSION_BYPASSED" in stderr))
                arm["cases"].append({"name": name, "command": receipt, "expected_negative": negative,
                                     "summary": summary, "matched_expected": matched})
                arm["expected_results"] &= matched
                print(json.dumps({"role": role, "name": name, "matched_expected": matched}), flush=True)
            if role == "candidate" and arm["expected_results"]:
                for token in (["replication::", "cluster::"] if args.features == "all" else ["replication::"]):
                    directory = args.output / role / (token[:-2] + "-regression")
                    row = gate.regression(args, executable, source, env, names, token, 1, directory)
                    arm["regressions"].append({"filter": token, "passed": row["passed"], "summary": row.get("summary")})
                    arm["expected_results"] &= row["passed"]
            gate.require(local.source_receipt(source, expected[role]) == before, "source changed")
            gate.require(gate.identity(executable) == artifact["elf"], "ELF changed")
            gate.save(args.output / "result.json", result)
        result["passed"] = all(arm["expected_results"] for arm in result["runs"].values())
    except Exception as error:
        result["error"] = repr(error)
        result["passed"] = False
    finally:
        result["ended_utc"] = gate.utc()
        gate.save(args.output / "result.json", result)
        lock.close()
    print(json.dumps({"passed": result["passed"], "output": str(args.output), "error": result.get("error")}), flush=True)
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
