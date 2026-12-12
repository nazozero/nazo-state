#!/usr/bin/env python3
"""Require exact source-bound resource outcomes and both actual compiler closures."""
import sys
sys.dont_write_bytecode = True

import argparse
import json
from pathlib import Path

from contract import TEST_NAMES, TARGET_NAME, HEALTHY_NAME, source_pins
from correctness import validate_test_record
from owned import require, save


def validate_arm(row, role):
    pins = source_pins()["arms"][role]
    require(row["role"] == role and row["complete"] is True and not row["failures"]
            and row["all_owned_groups_quiescent"] is True and not row["signals"],
            "arm did not finish with all actual owned work reaped")
    require(row["source_before"] == row["source_after"] and row["source_after"]["clean"] is True
            and row["source_after"]["commit"] == pins["commit"]
            and row["source_after"]["tree"] == pins["tree"], "source identity changed or differs")
    require(row["performance_executions"] == 0 and row["actual_no_lua_builds"] == 1
            and row["no_lua_product_executions"] == 0, "build-only configuration was misreported")
    require(row["actual_oracle_roster"] == sorted(TEST_NAMES), "actual selected inventory differs")
    require([item["name"] for item in row["test_runs"]] == TEST_NAMES,
            "actual sixteen-target order/roster differs")
    require(len(row["qualification_cpus"]) >= 2, "affinity configuration was not qualified")
    # The core first-party lib command is recorded with the exact source root.
    commands = row["builds"]["full-default"]["rustc_commands"]
    core = [item for item in commands if item["name"] == "nazo_state" and item["kind"] == "lib"]
    require(len(core) == 1, "missing exact core producer")
    repo = Path(core[0]["source_arguments"][0]).parent.parent
    passed = refuted = 0
    for item in row["test_runs"]:
        wanted = validate_test_record(item, repo, role, row["qualification_cpus"])
        require(item["complete"] is True and all(item[key] is value for key, value in wanted.items()),
                "actual recorded outcome differs from its full parsed contract")
        passed += item["passed"]
        refuted += item["refutation_reproduced"]
    require((passed, refuted) == ((15, 1) if role == "parent" else (16, 0))
            and (passed, refuted) == (row["actual_passed_tests"], row["actual_target_refutations"]),
            "pass/refutation counts are not actual test outcomes")
    labels = [name.rsplit("::", 1)[-1] for name in TEST_NAMES]
    stages = ["manifest-before", "rustc-version", "cargo-version", "format", "default-build",
              "oracle-roster", *labels, "no-lua-build", "manifest-after"]
    require([item["name"] for item in row["stages"]] == stages, "actual owned stage roster differs")
    for stage in row["stages"]:
        expected_exit = 101 if role == "parent" and stage["name"] == labels[0] else 0
        require(stage.get("spawn_attempted") is True and stage.get("owned_group") is not None
                and stage.get("waited") is True and stage.get("quiescent") is True
                and stage.get("exit_code") == expected_exit and not stage.get("timed_out")
                and stage.get("interruption") is None and not stage.get("signals"),
                "unreaped, interrupted or unexpected actual process outcome")
    require(set(row["builds"]) == {"full-default", "without-lua"}
            and all(value["fresh_all_local"] is True for value in row["builds"].values()),
            "missing fresh actual producer closure")
    require(set(row["elf_bodies"]) == {"full-default-server-lib-test", "without-lua-server-bin"}
            and all(value["roundtrip_verified"] is True and value["body"]["bytes"] > 0
                    for value in row["elf_bodies"].values()), "missing full lossless compiler ELF body")
    return {"passed": passed, "refuted": refuted,
            "cold": row["test_runs"][0]["markers"]["cold"],
            "healthy": next(item["markers"] for item in row["test_runs"] if item["name"] == HEALTHY_NAME),
            "actual_no_lua_builds": 1, "owned_stages": len(stages)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--summaries", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    record = {"schema": "pr158-lua-worker-status-layout-r6-pair-v1", "complete": False,
              "performance_executions": 0, "actual_passed_tests": 0,
              "actual_target_refutations": 0, "actual_no_lua_builds": 0, "arms": {}}
    try:
        files = sorted(args.summaries.rglob("summary.json"))
        require(len(files) == 2, "pair requires exactly two real arm summaries")
        arms = {}
        for file in files:
            row = json.loads(file.read_text())
            role = row["role"]
            require(role in ("parent", "candidate") and role not in arms, "duplicate or foreign arm")
            arms[role] = row
            result = validate_arm(row, role)
            record["arms"][role] = result
            record["actual_passed_tests"] += result["passed"]
            record["actual_target_refutations"] += result["refuted"]
            record["actual_no_lua_builds"] += result["actual_no_lua_builds"]
        require(set(arms) == {"parent", "candidate"}, "incomplete pair")
        parent, candidate = arms["parent"], arms["candidate"]
        for field in ("registry_lock_checksums", "rustc", "cargo", "helper"):
            require(parent[field] == candidate[field], "compiler/lock/helper contract differs: " + field)
        for configuration in ("full-default", "without-lua"):
            require(parent["builds"][configuration]["normalized_closure"]
                    == candidate["builds"][configuration]["normalized_closure"],
                    "actual paired Cargo closure differs: " + configuration)
        for oracle in ("crates/nazo-state-server/src/script/work_lifecycle_tests.rs",
                       "crates/nazo-state-server/src/embedded/worker_lifecycle_tests.rs",
                       "crates/nazo-state-server/src/script/work_tests.rs"):
            require(parent["source_before"]["files"][oracle] == candidate["source_before"]["files"][oracle],
                    "common oracle bytes differ: " + oracle)
        require(parent["elf_bodies"]["full-default-server-lib-test"]["body"]
                != candidate["elf_bodies"]["full-default-server-lib-test"]["body"],
                "arm test ELF bodies unexpectedly identical")
        require((record["actual_passed_tests"], record["actual_target_refutations"], record["actual_no_lua_builds"])
                == (31, 1, 2), "wrong actual paired outcomes")
        record["complete"] = True
    except BaseException as error:
        record["error"] = {"type": type(error).__name__, "message": str(error)}
    finally:
        save(args.output, record)
    return 0 if record["complete"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
