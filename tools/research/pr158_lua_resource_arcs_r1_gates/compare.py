#!/usr/bin/env python3
"""Compare only the fixed paired correctness/RNG receipts, never performance."""
import sys
sys.dont_write_bytecode = True

import argparse
import json
from pathlib import Path

from contract import source_pins
from owned import require, save


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--summaries", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    report = {"schema": "pr158-lua-resource-arcs-r1/paired-verification", "complete": False,
              "performance_executions": 0, "actual_unit_integration_tests": 0,
              "canonical_rng_observations": 0, "differences": [], "inputs": []}
    try:
        pins = source_pins()
        records = {}
        for path in sorted(args.summaries.rglob("summary.json")):
            row = json.loads(path.read_text())
            key = (row.get("scope"), row.get("role"))
            require(key not in records, "duplicate summary identity")
            records[key] = row
            report["inputs"].append(str(path))
        require(set(records) == {(scope, role) for scope in ("o0-correctness", "normal-rng")
                                 for role in ("parent", "native")}, "both actual arm summaries are required")
        for (scope, role), row in records.items():
            require(row["complete"] is True and row["all_owned_groups_quiescent"] is True
                    and not row["failures"] and row["contracts_validated"] is True,
                    "incomplete actual gate: " + scope + "/" + role)
            expected = pins["arms"][role]
            require(row["source_before"] == row["source_after"], "source changed during an actual gate")
            require(row["source_before"]["commit"] == expected["commit"]
                    and row["source_before"]["tree"] == expected["tree"], "unrecognized actual gate source")
        common, candidate = (records[("o0-correctness", role)] for role in ("parent", "native"))
        require(common["helper"] == candidate["helper"], "correctness harness was not identical")
        require(common["rustc"] == candidate["rustc"] and common["cargo"] == candidate["cargo"], "compiler identity differs")
        require(common["registry_lock_checksums"] == candidate["registry_lock_checksums"], "registry lock checksums differ")
        for configuration in ("default", "no-lua"):
            require(common["builds"][configuration]["normalized_closure"] == candidate["builds"][configuration]["normalized_closure"],
                    "actual package/target/feature/profile closure differs: " + configuration)
            require(common["builds"][configuration]["fresh_all_local"] is True
                    and candidate["builds"][configuration]["fresh_all_local"] is True,
                    "first-party freshness was not proved")
        for arm in (common, candidate):
            require(arm["passed_tests"] == 11 and arm["no_lua_actual_lib_bin_build"] is True,
                    "the fixed 11 tests and real no-Lua build did not finish")
            require(len(arm["elf_bodies"]) == 5 and all(body["roundtrip_verified"] for body in arm["elf_bodies"].values()),
                    "actual three test and two service ELF bodies are not preserved")
        for left, right in zip(common["test_runs"], candidate["test_runs"]):
            require(left["expected_names"] == right["expected_names"] == left["listed_names"] == right["listed_names"],
                    "actual selected tests differ across arms")
            require(left["actual_summary"] == right["actual_summary"], "actual test counts/filter counts differ")
        report["actual_unit_integration_tests"] = common["passed_tests"] + candidate["passed_tests"]
        report["no_lua_actual_lib_bin_builds"] = 2
        report["retained_correctness_elf_bodies"] = 10
        left, right = (records[("normal-rng", role)] for role in ("parent", "native"))
        require(left["helper"] == right["helper"] == common["helper"], "RNG wrapper differs from the fixed gate")
        require(left["normal"]["feature_contract"] == right["normal"]["feature_contract"]
                and left["normal"]["normal_profile"] == right["normal"]["normal_profile"],
                "actual normal feature/profile contracts differ")
        for lmode, rmode in zip(left["modes"], right["modes"]):
            require(lmode["mode"] == rmode["mode"] and lmode["canonical_row_count"] == rmode["canonical_row_count"] == 118,
                    "actual original RNG mode/row count differs")
            require(lmode["scenario"] == rmode["scenario"] and lmode["transport"] == rmode["transport"],
                    "original RNG source differs across arms")
            for index, (a, b) in enumerate(zip(lmode["canonical_rows"], rmode["canonical_rows"])):
                if a != b:
                    report["differences"].append({"mode": lmode["mode"], "row": index, "parent": a, "native": b})
            report["canonical_rng_observations"] += len(lmode["canonical_rows"]) + len(rmode["canonical_rows"])
        require(report["canonical_rng_observations"] == 472 and not report["differences"], "original RNG ordered results differ")
        report["normal_recipe_elf_count"] = 12
        report["source_pair"] = {role: {key: pins["arms"][role][key] for key in ("commit", "tree")}
                                 for role in ("parent", "native")}
        report["scope"] = "O0 correctness and original RNG contract on normal O3 full-feature services; no performance acceptance"
        report["complete"] = True
    except BaseException as error:
        report["failure"] = {"type": type(error).__name__, "message": str(error)}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    save(args.output, report)
    print(json.dumps(report, sort_keys=True), flush=True)
    return 0 if report["complete"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
