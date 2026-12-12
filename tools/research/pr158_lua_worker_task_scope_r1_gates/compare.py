#!/usr/bin/env python3
"""Validate ten actual test executions, including one precise old failure."""
import sys
sys.dont_write_bytecode = True
import argparse
import json
from pathlib import Path
from contract import TEST_NAMES, TARGET_NAME, source_pins
from owned import require, save


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--summaries", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    record = {"schema": "pr158-lua-worker-task-scope-r1/paired-verification", "complete": False,
              "actual_passed_tests": 0, "actual_target_refutations": 0, "performance_executions": 0}
    try:
        pins = source_pins()
        rows = [json.loads(path.read_text()) for path in args.summaries.rglob("summary.json")]
        require(len(rows) == 2 and {row["role"] for row in rows} == {"parent", "fixed"}, "missing or duplicate actual arm summaries")
        arms = {row["role"]: row for row in rows}
        record["arms"] = arms
        record["healthy_task_lifecycle"] = {}
        for role, row in arms.items():
            require(row["complete"] is True and row["contracts_validated"] is True
                    and row["all_owned_groups_quiescent"] is True and not row["failures"], "incomplete or failed arm")
            require(row["source_before"] == row["source_after"], "source changed during tests")
            require(row["source_before"]["commit"] == pins["arms"][role]["commit"]
                    and row["source_before"]["tree"] == pins["arms"][role]["tree"], "actual arm source differs")
            require(row["actual_oracle_roster"] == sorted(TEST_NAMES), "actual roster differs")
            require([test["name"] for test in row["test_runs"]] == TEST_NAMES
                    and all(test["complete"] for test in row["test_runs"]), "actual target order/count differs")
            require(set(row["elf_bodies"]) == {"full-default-server-lib-test"}
                    and row["elf_bodies"]["full-default-server-lib-test"]["roundtrip_verified"] is True,
                    "missing complete actual test ELF body")
            require(row["build"]["fresh_all_local"] is True and row["performance_executions"] == 0,
                    "not the frozen fresh correctness build")
            wanted = (4, 1) if role == "parent" else (5, 0)
            require((row["actual_passed_tests"], row["actual_target_refutations"]) == wanted,
                    "passed tests must not count the parent failure")
            target = row["test_runs"][0]
            old = role == "parent"
            require(len(target["panic_headers"]) == (1 if old else 0),
                    "paired healthy target emitted an additional or unexpected thread panic")
            require(target["name"] == TARGET_NAME
                    and target["boundary_observations"] == [{
                        "waiters": 2 if old else 1, "completions": 2 if old else 1,
                        "wake": 4 if old else 2, "response": True, "permit_retired": True,
                        "natural_shutdown": not old}], "paired healthy-task boundary differs")
            require(target["external_drop_observations"] == [{
                        "waiters": 1 if old else 0, "completions": 1 if old else 0,
                        "wake": 2 if old else 0}], "paired external-drop ownership differs")
            require(target["terminal_observations"] == [{
                        "source_owners": 1, "runtime_owners": 0, "completions_owners": 0,
                        "wake_owners": 0, "natural_shutdown": not old, "forced_loop_exit": old}],
                    "parent controlled cleanup must not be reported as fixed natural shutdown")
            require(target["exit_code"] == (101 if old else 0)
                    and target["passed"] is (not old)
                    and target["refutation_reproduced"] is old,
                    "paired healthy-task result differs")
            record["healthy_task_lifecycle"][role] = {
                "boundary": target["boundary_observations"][0],
                "after_external_drop": target["external_drop_observations"][0],
                "terminal": target["terminal_observations"][0],
                "panic_headers": target["panic_headers"],
                "natural_worker_exit_demonstrated": not old,
                "parent_assertion_after_controlled_test_cleanup": old,
            }
            record["actual_passed_tests"] += row["actual_passed_tests"]
            record["actual_target_refutations"] += row["actual_target_refutations"]
        parent, fixed = arms["parent"], arms["fixed"]
        for field in ("registry_lock_checksums", "rustc", "cargo"):
            require(parent[field] == fixed[field], "paired compiler/lock contract differs: " + field)
        require(parent["helper"] == fixed["helper"], "arms used different helper/source contracts")
        require(parent["build"]["normalized_closure"] == fixed["build"]["normalized_closure"], "actual paired Cargo closure differs")
        oracle = "crates/nazo-state-server/src/script/work_tests.rs"
        require(parent["source_before"]["files"][oracle] == fixed["source_before"]["files"][oracle], "common oracle bytes differ")
        require(parent["elf_bodies"]["full-default-server-lib-test"]["body"]
                != fixed["elf_bodies"]["full-default-server-lib-test"]["body"], "arm ELF bodies unexpectedly identical")
        require((record["actual_passed_tests"], record["actual_target_refutations"]) == (9, 1), "wrong actual final counts")
        old = parent["test_runs"][0]
        require(old["name"] == TARGET_NAME and old["exit_code"] == 101 and old["refutation_reproduced"] is True
                and old["passed"] is False and old["infrastructure_watchdog_reported"] is False,
                "old exact target failure is not retained as failure")
        record["complete"] = True
    except BaseException as error:
        record["error"] = {"type": type(error).__name__, "message": str(error)}
    finally:
        save(args.output, record)
    return 0 if record["complete"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
