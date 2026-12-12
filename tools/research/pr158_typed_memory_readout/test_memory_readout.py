#!/usr/bin/env python3
"""Pure frozen-inventory and synthetic boundary checks; no artifact or product."""
import copy
import json
import unittest

import memory_readout as module


def fixture(case):
    before = dict(pid=101, start_ticks=37, threads=2, boundary="before", sample_monotonic_ns=1000,
                  pss_kib=18, memory_rollup_kib=dict(Rss=24, Pss=18, Pss_Anon=8, Pss_File=10, Pss_Shmem=0))
    after = copy.deepcopy(before)
    after.update(boundary="after", sample_monotonic_ns=1100)
    return dict(before=before, after=after,
                process_before={"embedded": copy.deepcopy(before)}, process_after={"embedded": copy.deepcopy(after)},
                requested_ms=case["ms"], max_ms=case["max_ms"], min_batches=case["min_batches"],
                batch_cap_per_client=case["max_batches"], wal_budget_bytes=case["max_wal_mib"] * 1024 * 1024)


class MemoryControls(unittest.TestCase):
    def test_exact_frozen_120_windows_and_15_metadata(self):
        scope = module.freeze()
        self.assertEqual(len(scope["windows"]), 15 * 4 * 2)
        self.assertEqual(len(scope["required"]), 135)
        self.assertEqual(sum(path.endswith("/measurement.json") for path in scope["required"]), 120)
        self.assertEqual(sum(path.endswith("/metadata.json") for path in scope["required"]), 15)
        self.assertEqual(scope["origin_evidence"]["old_selected_members"], 87)
        self.assertEqual(scope["origin_evidence"]["intersection_with_old_selection"], [])
        self.assertEqual(set(scope["required"]), set(scope["selected_directory_metadata"]))
        self.assertTrue(all("/ab/" in path and "/aa/" not in path for path in scope["required"]))
        self.assertEqual(scope["sources"]["baseline"]["sha"], "c7218b734c300c207c6f69959338aad2eb4e9fb3")
        self.assertEqual(scope["sources"]["candidate"]["sha"], "53d5476e0b152e5581ef0699f5bdbab9110ea0a7")

    def test_explicit_selector_never_falls_back_to_original_selection(self):
        scope = module.freeze()
        for path in scope["required"]:
            self.assertTrue(module.reader.scope_selected(path, scope))
            self.assertFalse(module.reader.selected(path))
        for old in ("status.json", "build/receipt.json", "build/commands/001-cargo.json",
                    "measurements/plan.json", "measurements/measurements/ab/summary.json"):
            self.assertTrue(module.reader.scope_selected(old, {}))
            self.assertFalse(module.reader.scope_selected(old, scope))
        for forbidden in ("measurements/measurements/aa/x/measurement.json",
                          "measurements/measurements/ab/runs.jsonl", "build/bin/server"):
            self.assertFalse(module.reader.scope_selected(forbidden, scope))

    def test_original_measurement_is_not_rewritten(self):
        case = module.freeze()["cases"][0]
        value = fixture(case)
        body = json.dumps(value, sort_keys=True)
        module.measurement(value, case)
        self.assertEqual(json.dumps(value, sort_keys=True), body)
        self.assertNotIn("role", value)
        self.assertNotIn("source_sha", value)
        self.assertNotIn("paired_ratio", value)

    def test_incarnation_missing_category_and_alias_mismatch_fail(self):
        case = module.freeze()["cases"][0]
        for variant in ("pid", "start_ticks", "category", "boundary", "alias", "budget"):
            with self.subTest(variant=variant):
                value = fixture(case)
                after = value["process_after"]["embedded"]
                if variant in ("pid", "start_ticks"):
                    after[variant] += 1
                    value["after"] = copy.deepcopy(after)
                elif variant == "category":
                    del after["memory_rollup_kib"]["Pss_File"]
                    value["after"] = copy.deepcopy(after)
                elif variant == "boundary":
                    after["boundary"] = "before"
                    value["after"] = copy.deepcopy(after)
                elif variant == "alias":
                    value["after"]["pid"] += 1
                else:
                    value["requested_ms"] += 1
                with self.assertRaises(module.reader.Hold):
                    module.measurement(value, case)

    def test_cell_metadata_binds_original_plan_and_roles(self):
        scope = module.freeze()
        case = scope["cases"][0]
        value = dict(cell=case, roles=scope["roles"], blocks=4, aa_eligible=True,
                     plan_sha256=scope["origin_evidence"]["ordinary_plan"]["sha256"],
                     profile=scope["profile"], topology=scope["topology"])
        module.metadata(value, case, scope)
        for key, changed in (("blocks", 3), ("roles", ["baseline_a", "baseline_b"]),
                             ("plan_sha256", "0" * 64), ("aa_eligible", False)):
            altered = copy.deepcopy(value)
            altered[key] = changed
            with self.subTest(key=key), self.assertRaises(module.reader.Hold):
                module.metadata(altered, case, scope)


if __name__ == "__main__":
    unittest.main()
