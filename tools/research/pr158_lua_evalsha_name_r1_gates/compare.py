#!/usr/bin/env python3
"""Validate eight actual common tests; keep original normal build outcomes separate."""
import sys
sys.dont_write_bytecode = True
import argparse
import json
from pathlib import Path
from contract import TEST_NAMES, source_pins
from owned import require, save


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--summaries", type=Path, required=True)
    parser.add_argument("--normal-result", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    record = {"schema": "pr158-lua-evalsha-name-r1/paired-verification", "complete": False,
              "semantic_pair_complete": False, "actual_passed_tests": 0,
              "normal_job_result": args.normal_result, "performance_executions": 0}
    try:
        pins = source_pins()
        rows = [json.loads(path.read_text()) for path in args.summaries.rglob("summary.json")]
        require(len(rows) == 2 and {row["role"] for row in rows} == {"parent", "native"},
                "missing or duplicate actual arm summaries")
        arms = {row["role"]: row for row in rows}
        record["arms"] = arms
        for role, row in arms.items():
            require(row["complete"] is True and row["contracts_validated"] is True
                    and row["all_owned_groups_quiescent"] is True and not row["failures"],
                    "incomplete or failed semantic arm")
            require(row["source_before"] == row["source_after"], "source changed during tests")
            require(row["source_before"]["commit"] == pins["arms"][role]["commit"]
                    and row["source_before"]["tree"] == pins["arms"][role]["tree"], "actual arm source differs")
            require(row["actual_oracle_roster"] == sorted(TEST_NAMES), "actual roster differs")
            require([test["name"] for test in row["test_runs"]] == TEST_NAMES
                    and all(test["complete"] and test["passed"] for test in row["test_runs"]),
                    "actual passing target order/count differs")
            for test in row["test_runs"]:
                require(test["exit_code"] == 0 and test["announced_tests"] == [1]
                        and len(test["actual_summary"]) == 1
                        and test["actual_summary"][0][:5] == ["ok", "1", "0", "0", "0"]
                        and test["actual_passed_names"] == [test["name"]],
                        "actual exact test result is not one clean pass")
            require(set(row["elf_bodies"]) == {"full-default-server-lib-test"}
                    and row["elf_bodies"]["full-default-server-lib-test"]["roundtrip_verified"] is True,
                    "missing complete actual test ELF body")
            require(row["build"]["fresh_all_local"] is True and row["performance_executions"] == 0,
                    "not the frozen fresh correctness build")
            require(row["actual_passed_tests"] == 4, "four actual common test passes required per arm")
            record["actual_passed_tests"] += row["actual_passed_tests"]
        parent, native = arms["parent"], arms["native"]
        for field in ("registry_lock_checksums", "rustc", "cargo"):
            require(parent[field] == native[field], "paired compiler/lock contract differs: " + field)
        require(parent["helper"] == native["helper"], "arms used different helper/source contracts")
        require(parent["build"]["normalized_closure"] == native["build"]["normalized_closure"],
                "actual paired Cargo closure differs")
        oracle = "crates/nazo-state-server/src/script/digest_tests.rs"
        require(parent["source_before"]["files"][oracle] == native["source_before"]["files"][oracle],
                "common oracle bytes differ")
        require(parent["elf_bodies"]["full-default-server-lib-test"]["body"]
                != native["elf_bodies"]["full-default-server-lib-test"]["body"],
                "arm ELF bodies unexpectedly identical")
        require(record["actual_passed_tests"] == 8, "wrong actual final test count")
        record["semantic_pair_complete"] = True
        # This records the CI matrix result, not a substitute for raw normal
        # manifest/ELF audit. The normal wrappers retain those complete bodies.
        require(args.normal_result == "success", "the original normal artifact matrix did not succeed")
        record["complete"] = True
    except BaseException as error:
        record["error"] = {"type": type(error).__name__, "message": str(error)}
    finally:
        save(args.output, record)
    return 0 if record["complete"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
