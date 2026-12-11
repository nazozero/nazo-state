"""Control the prospective catalog study's measurement-admission boundaries.

These checks never launch a server, Rust build or performance observation.
"""

import copy
import hashlib
import itertools
import json
from pathlib import Path
import subprocess
import unittest

import lua_remote_ci as builder
import lua_research_analyze as analyzer


ROOT = Path(__file__).resolve().parents[2]
PROTOCOL = json.loads(Path(__file__).with_name("warm_catalog_protocol.json").read_text())


def passing_summary():
    cases = []
    for path, mode, workload in itertools.product(PROTOCOL["paths"], PROTOCOL["modes"], PROTOCOL["workloads"]):
        cases.append({"path": path, "mode": mode, "workload": workload,
            "catalog_state": "public-command", "valid": True,
            "aa_attribution_gate": {"passed": True, "panel_valid": True,
                "metrics": {name: {"lower": bounds[0], "upper": bounds[1],
                    "median_peer_over_parent": 1.0, "passed": True}
                    for name, bounds in PROTOCOL["aa_bounds_peer_over_parent"].items()}}})
    return {"valid": True, "panels": [{"comparison": "A/A", "valid": True,
        "catalog_state": "public-command", "planned_cells": 96, "observed_cells": 96, "cases": cases}]}


def primed_result():
    return {"catalog_state": "public-command", "catalog_prime": {
        **copy.deepcopy(analyzer.CATALOG_PRIME_CONTRACT),
        "command_reply_bytes": 12345, "command_reply_sha1": "a" * 40,
        "preprocessing_seconds": 0.1}}


class WarmCatalogControls(unittest.TestCase):
    def test_exact_pair_sources_have_the_declared_complete_inventory(self):
        for role in ("parent_commit", "candidate_commit"):
            source = subprocess.check_output(["git", "show",
                PROTOCOL[role] + ":crates/nazo-state-server/src/commands/catalog.json"], cwd=ROOT)
            self.assertEqual(hashlib.sha256(source).hexdigest(), PROTOCOL["preprocessing"]["source_catalog_sha256"])
            rows = json.loads(source)
            inventory = sorted((row[0].lower(), row[1]) for row in rows.values())
            self.assertEqual(len(inventory), len({name for name, _ in inventory}))
            self.assertEqual(sum("|" not in name for name, _ in inventory), 461)
            self.assertEqual(len(inventory), 693)
            encoded = "".join(f"{name}\0{arity}\n" for name, arity in inventory).encode()
            self.assertEqual(hashlib.sha1(encoded).hexdigest(), PROTOCOL["preprocessing"]["inventory_sha1"])
            self.assertTrue({"get", "fcall", "config|get"} <= {name for name, _ in inventory})

    def test_all_eight_passing_aa_cases_allow_ab(self):
        decision = builder.warm_catalog_aa_decision(passing_summary(), PROTOCOL)
        self.assertTrue(decision["ab_allowed"])
        self.assertEqual((decision["aa_cells"], decision["aa_cases"], decision["failed_cases"]), (96, 8, []))

    def test_one_adverse_case_stops_every_ab_cell(self):
        summary = passing_summary()
        case = summary["panels"][0]["cases"][-1]
        gate = case["aa_attribution_gate"]
        gate["metrics"]["p99_us"].update(median_peer_over_parent=1.150001, passed=False)
        gate["passed"] = False
        decision = builder.warm_catalog_aa_decision(summary, PROTOCOL)
        self.assertFalse(decision["ab_allowed"])
        self.assertEqual(decision["failed_cases"], [{"path": "tcp", "mode": "memory", "workload": "get"}])

    def test_incomplete_duplicate_wrong_state_or_invalid_aa_never_admit_ab(self):
        variants = []
        summary = passing_summary(); summary["valid"] = False; variants.append(summary)
        summary = passing_summary(); summary["panels"][0]["observed_cells"] = 95; variants.append(summary)
        summary = passing_summary(); summary["panels"][0]["cases"].pop(); variants.append(summary)
        summary = passing_summary(); summary["panels"][0]["cases"][-1] = summary["panels"][0]["cases"][0]; variants.append(summary)
        summary = passing_summary(); summary["panels"][0]["catalog_state"] = "as-is"; variants.append(summary)
        summary = passing_summary(); summary["panels"][0]["cases"][0]["aa_attribution_gate"]["panel_valid"] = False; variants.append(summary)
        for index, summary in enumerate(variants):
            with self.subTest(index=index), self.assertRaises(ValueError):
                builder.warm_catalog_aa_decision(summary, PROTOCOL)

    def test_changed_bounds_nonfinite_metrics_and_false_gate_claims_are_rejected(self):
        for mutation in ({"lower": 0.90}, {"median_peer_over_parent": float("nan")},
                         {"median_peer_over_parent": 1.2}, {"passed": 1}):
            summary = passing_summary()
            summary["panels"][0]["cases"][0]["aa_attribution_gate"]["metrics"]["commands_per_second"].update(mutation)
            with self.subTest(mutation=mutation), self.assertRaises(ValueError):
                builder.warm_catalog_aa_decision(summary, PROTOCOL)

    def test_catalog_proof_rejects_missing_changed_or_boolean_count(self):
        self.assertEqual(analyzer.catalog_contract({}, "as-is"), {"catalog_state": "as-is"})
        self.assertEqual(analyzer.catalog_contract(primed_result(), "public-command")["catalog_state"], "public-command")
        for mutation in ({"top_level_commands": True}, {"total_rows_including_subcommands": 692},
                         {"verified": 1}, {"requests": [["COMMAND", "INFO", "GET"]]},
                         {"preprocessing_seconds": float("inf")}, {"command_reply_sha1": "z" * 40}):
            result = primed_result()
            result["catalog_prime"].update(mutation)
            with self.subTest(mutation=mutation), self.assertRaises(analyzer.EvidenceError):
                analyzer.catalog_contract(result, "public-command")
        for result, state in (({}, "public-command"), (primed_result(), "as-is")):
            with self.assertRaises(analyzer.EvidenceError):
                analyzer.catalog_contract(result, state)

    def test_warm_aa_cannot_calibrate_legacy_ab_and_duplicate_aa_cannot_pass(self):
        case = {"path": "tcp", "mode": "memory", "workload": "get", "catalog_state": "public-command",
            "p99_reporting": {}, "aa_attribution_gate": {"passed": True}}
        aa = {"comparison": "A/A", "cases": [copy.deepcopy(case)]}
        ab = {"comparison": "A/B", "cases": [copy.deepcopy(case)]}
        self.assertTrue(analyzer.matching_attribution([aa, ab])[0]["aa_attribution_passed"])
        ab["cases"][0]["catalog_state"] = "as-is"
        mismatch = analyzer.matching_attribution([aa, ab])[0]
        self.assertFalse(mismatch["aa_attribution_passed"])
        self.assertEqual(mismatch["matching_aa_cases"], 0)
        ab["cases"][0]["catalog_state"] = "public-command"
        duplicate = analyzer.matching_attribution([aa, copy.deepcopy(aa), ab])[0]
        self.assertFalse(duplicate["aa_attribution_passed"])
        self.assertEqual(duplicate["matching_aa_cases"], 2)


if __name__ == "__main__":
    unittest.main()
