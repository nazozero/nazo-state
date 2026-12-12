#!/usr/bin/env python3
"""Compare actual completed semantic arms; retain refusal if either arm is absent."""
import sys
sys.dont_write_bytecode = True

import argparse
import json
from pathlib import Path

from contract import ORACLE_NAMES, identity, require_success, source_pins
from owned import require, save


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--summaries", type=Path, required=True)
    parser.add_argument("--normal-result", choices=("success", "failure", "cancelled", "skipped"), required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    result = {"schema": "pr158-lua-callback-cell-r1/pair-comparison", "complete": False,
              "semantic_pair_complete": False, "normal_jobs_result": args.normal_result,
              "source_pair": {role: {key: value[key] for key in ("commit", "tree")}
                              for role, value in source_pins()["arms"].items()},
              "actual_passed_tests": 0, "actual_semantic_elf_bodies": 0,
              "performance_executions": 0, "failures": [], "inputs": {}}
    try:
        summaries = {}
        for path in sorted(args.summaries.rglob("summary.json")):
            item = json.loads(path.read_text())
            role = item["role"]
            require(role in ("parent", "candidate") and role not in summaries,
                    "unexpected or duplicate semantic summary")
            result["inputs"][role] = {"path": str(path), **identity(path)}
            summaries[role] = require_success(item, role)
        require(set(summaries) == {"parent", "candidate"}, "actual semantic arm is missing")
        parent, candidate = summaries["parent"], summaries["candidate"]
        for key in ("metadata", "wrapper_before", "wrapper_after", "rustc", "cargo"):
            require(parent[key] == candidate[key], "paired semantic contract differs: " + key)
        for key in ("helper_pins", "product_pins", "harness_commit", "harness_tree"):
            require(parent["helper"][key] == candidate["helper"][key], "paired helper identity differs")
        require(parent["build"]["normalized_closure"] == candidate["build"]["normalized_closure"],
                "actual producer/feature/profile closure differs")
        require(candidate["parent_proof"]["summary"] == {
            key: result["inputs"]["parent"][key] for key in ("bytes", "sha256")},
                "candidate was not gated by this successful parent summary")
        require(candidate["parent_proof"]["lock"] == parent["metadata"]["resolved_lock"],
                "candidate did not consume the actual parent frozen lock")
        result.update(semantic_pair_complete=True, actual_passed_tests=14,
                      actual_semantic_elf_bodies=2, test_names_each=ORACLE_NAMES,
                      frozen_lock=parent["metadata"]["resolved_lock"],
                      normalized_metadata=parent["metadata"],
                      normalized_compiler_closure=parent["build"]["normalized_closure"],
                      elf_bodies={role: row["elf_bodies"]["callback-contract"]
                                  for role, row in summaries.items()},
                      normal_validation_scope="Original normal ci-build validates each arm's actual full O3 closure, first-party freshness, five original driver links and six ELF bodies; these separate artifacts remain authoritative. This comparison does not run normal products or benchmarks.")
        require(args.normal_result == "success", "normal artifact jobs did not both succeed")
        result["complete"] = True
    except BaseException as error:
        result["failures"].append({"type": type(error).__name__, "message": str(error)})
    save(args.output, result)
    print(json.dumps({key: result[key] for key in ("complete", "semantic_pair_complete", "actual_passed_tests",
                                                  "actual_semantic_elf_bodies", "normal_jobs_result", "failures")}, indent=2))
    return 0 if result["complete"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
