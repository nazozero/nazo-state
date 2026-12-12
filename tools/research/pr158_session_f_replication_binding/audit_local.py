#!/usr/bin/env python3
"""Read existing local logs with the corrected stream reader; never run product code."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import traceback

import run_gate as gate

sys.dont_write_bytecode = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("result_root", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[3])
    args = parser.parse_args()
    root = args.result_root.resolve()
    output = args.output or root / "corrected-audit.json"
    gate.require(not output.exists(), "corrected audit output already exists; preserve it")
    inputs = {}

    def text(path):
        inputs[str(path.relative_to(root))] = gate.identity(path)
        return path.read_text()

    def read(path):
        return json.loads(text(path))

    result = {"schema": "pr158-f-binding-corrected-local-audit-v1", "passed": False,
              "product_reruns": 0, "build_reruns": 0, "started_utc": gate.utc(),
              "reader": gate.identity(gate.__file__), "auditor": gate.identity(__file__),
              "original_results_rewritten": False, "arms": {}, "errors": []}
    try:
        original = read(root / "result.json")
        plan = gate.validate_plan(original["plan"])
        result["source_pair"] = {role: plan[role] for role in ("parent", "candidate")}
        result["original_gate_passed"] = original["passed"]
        result["original_failures"] = original["failures"]
        resource = {}
        for role in ("parent", "candidate"):
            names = gate.parse_test_list(text(root / role / "test-list/stdout.log"))
            gate.require(names == read(root / role / "test-list/tests.json"), "saved test list differs from original stdout")
            arm = {"exact": [], "regressions": {}}
            for index, case in enumerate(gate.selected_cases(plan, original["features"])):
                directory = root / role / "cases" / f"{index:03d}"
                command = read(directory / "command.json")
                gate.successful(command, role + " original exact")
                gate.require(command["command"][1:] == [case["name"], "--exact", "--nocapture", "--test-threads=1", "--color=never"],
                             "original command is not the frozen exact test")
                stdout, stderr = text(directory / "stdout.log"), text(directory / "stderr.log")
                parsed = gate.passing_outer_stdout(stdout, [case["name"]], len(names))
                gate.nested_stderr_receipts(stderr, [case["name"]], len(names))
                arm["exact"].append({"name": case["name"], "summary": parsed["summary"]})
                if case.get("receipt_marker") == gate.RESOURCE_MARKER:
                    metric = gate.parse_resource_receipt(stdout + "\n" + stderr, gate.RESOURCE_MARKER)
                    gate.require(metric == read(directory / "resource-receipt.json"), "resource receipt differs from original output")
                    resource[role] = gate.validate_resource(metric)
            if role == "candidate":
                prefixes = ["replication::"] + (["cluster::"] if original["features"] == "all" else [])
                for prefix in prefixes:
                    directory = root / role / (prefix[:-2] + "-regression")
                    command = read(directory / "command.json")
                    gate.successful(command, "original " + prefix)
                    gate.require(command["command"][1:] == [prefix, "--nocapture", "--test-threads=1", "--color=never"], "original regression command differs")
                    selected = sorted(name for name in names if prefix in name)
                    minimum = plan["minimum_replication_tests"][original["features"]] if prefix == "replication::" else plan["minimum_cluster_tests"]
                    gate.require(len(selected) >= minimum, "regression fell below the frozen minimum")
                    old = read(directory / "result.json")
                    gate.require(old["selected_tests"] == selected, "original selected names differ from executable --list")
                    parsed = gate.passing_outer_stdout(text(directory / "stdout.log"), selected, len(names))
                    parsed["nested_stderr_reports"] = gate.nested_stderr_receipts(text(directory / "stderr.log"), selected, len(names))
                    parsed["original_passed"] = old["passed"]
                    parsed["original_reader_error"] = old.get("error")
                    arm["regressions"][prefix] = parsed
            result["arms"][role] = arm
        child_path = "crates/nazo-state-server/src/replication/failover/lock_tests.rs"
        source = read(root / "sources/candidate.json")
        body = subprocess.check_output(["git", "-C", str(args.repo), "show", f"{plan['candidate']}:{child_path}"])
        child_identity = {"bytes": len(body), "sha256": hashlib.sha256(body).hexdigest()}
        gate.require(child_identity == source["inputs"][child_path], "nested child wrapper differs from the compiled source receipt")
        result["nested_wrapper_source"] = {"path": child_path, "commit": plan["candidate"], **child_identity}
        result["scoped_correctness_passed"] = True
        result["resource_observations"] = {role: {"follower_bytes": metric["follower_bytes"],
            "initialize": {key: metric["initialize"][key] for key in ("allocations", "live_allocations", "live_bytes")},
            "cold_construct_drop": {key: metric["cold_construct_drop"][key] for key in
                ("allocations", "deallocations", "reallocations", "requested_bytes", "released_bytes", "live_allocations", "live_bytes")}}
            for role, metric in resource.items()}
        result["resource_policy"] = plan["resource_policy"]
        result["cold_zero_scope_violations"] = [{"role": role, "field": key, "actual": metric["cold_construct_drop"][key], "expected": 0}
            for role, metric in resource.items() for key in ("live_allocations", "live_bytes") if metric["cold_construct_drop"][key] != 0]
        try:
            gate.compare_resources(resource["parent"], resource["candidate"], plan["resource_policy"])
            result["resource_policy_passed"] = True
            result["passed"] = True
        except gate.GateError as error:
            result["resource_policy_passed"] = False
            result["resource_policy_error"] = str(error)
    except Exception as error:
        result["errors"].append({"error": repr(error), "traceback": traceback.format_exc()})
    unchanged = all(gate.identity(root / name) == identity for name, identity in inputs.items())
    result["original_inputs_unchanged"] = unchanged
    result["original_inputs"] = inputs
    result["passed"] = result["passed"] and unchanged and not result["errors"]
    result["ended_utc"] = gate.utc()
    gate.save(output, result)
    print(json.dumps({"scoped_correctness_passed": result.get("scoped_correctness_passed", False),
                      "resource_policy_passed": result.get("resource_policy_passed", False),
                      "overall_passed": result["passed"], "audit_errors": len(result["errors"]),
                      "original_inputs_unchanged": unchanged, "output": str(output)}))
    return 0 if unchanged and not result["errors"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
