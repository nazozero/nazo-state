#!/usr/bin/env python3
"""Check the endpoint experiment contract without builds or workloads."""
import argparse
import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest import mock

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


cloud = load("g_endpoints_cloud", HERE / "cloud.py")
runner = load("g_endpoints_runner", HERE / "run.py")
FROZEN_920 = {
    "pr158_session_g/build.py": "c3577a8211c827d16c3d690f6cdce2ef0a1165a05efd6859e980fa1b4eca6e5b",
    "pr158_session_g/durability.py": "4e0c631003f41bf399bf40adf7a5f38e000656c076aab8e1c57e4c186e5960f9",
    "pr158_session_g/driver.rs": "1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15",
    "pr158_performance/run.py": "47353f98fddb3335b6b968111ab6a198772384f19a33133f3782be4b2b3a8820",
}
EXPECTED_CELLS = [
    (surface, mode, workload)
    for surface in ("native", "commands", "tcp")
    for mode, workloads in (("memory", ("topk-collision-high", "topk-collision-small",
                                        "topk-matched", "topk-decay-one", "kv-get", "kv-set")),
                            ("write", ("topk-collision-high", "topk-decay-one", "kv-set")),
                            ("sync", ("topk-collision-high", "topk-decay-one", "kv-set")))
    for workload in workloads
]


def args(phase="full-topk-endpoints", **extra):
    return SimpleNamespace(phase=phase, candidates=list(cloud.NATIVE_CANDIDATES),
                           budget_seconds=3600, build_timeout=1200,
                           wal_bound_profile="source-v1", **extra)


class Contract(unittest.TestCase):
    def test_published_source_and_cache_control(self):
        self.assertRegex(cloud.ENDPOINTS, "^[0-9a-f]{40}$")
        self.assertEqual(cloud.RECIPES["topk-endpoints"], [
            (cloud.BASE, cloud.CACHE, [cloud.TOPK_PATH]),
            (cloud.CACHE, cloud.ENDPOINTS, [cloud.TOPK_PATH]),
        ])
        self.assertIn(cloud.ENDPOINTS, (HERE / "endpoints-contract.md").read_text())
        self.assertEqual(cloud.CACHE, "6f3e7a0807aafeb78c6c3f14b57a4218d0695649")

    def test_driver_build_and_existing_durability_stay_frozen(self):
        for path, expected in FROZEN_920.items():
            with self.subTest(path=path):
                self.assertEqual(hashlib.sha256((HERE.parent / path).read_bytes()).hexdigest(), expected)

    def test_all_36_cells_share_the_four_pair_contract(self):
        declared = cloud.declaration(args())
        self.assertEqual(len(set(EXPECTED_CELLS)), 36)
        self.assertEqual(declared["declared_comparison_cells"], 36)
        self.assertEqual(declared["pairs"], 4)
        self.assertEqual(declared["window_ms"], {"aa": 1000, "ab": 1500})
        self.assertEqual(declared["candidate_order"], ["topk-endpoints"])
        self.assertEqual(declared["control"], {"topk-endpoints": "topk-cache"})
        self.assertEqual(declared["schedule_per_cell"],
                         [["control", "candidate"], ["candidate", "control"]] * 2)
        self.assertEqual(declared["nominal_timed_intervals_seconds_if_all_aa_pass"], 720)
        self.assertEqual(declared["caps"], {"cell_max_ms": 15000, "wal_mib": 512,
                         "job_seconds": 3600, "one_build_seconds": 1200, "wal_bound_profile": "source-v1"})

    def test_existing_phase_defaults_do_not_expand(self):
        self.assertEqual(cloud.NATIVE_CANDIDATES,
                         ("topk-cache", "twa", "gorilla", "capacity", "topk-zero", "hll"))
        for phase, count in (("native-screen", 37), ("full-topk-zero", 30), ("full-hll", 33),
                             ("full-topk-cache", 30), ("full-twa", 30), ("full-capacity", 30)):
            with self.subTest(phase=phase):
                declared = cloud.declaration(args(phase))
                self.assertEqual(declared["declared_comparison_cells"], count)
                self.assertEqual(declared["pairs"], 4)
                self.assertNotIn("topk-endpoints", declared["candidate_order"])
        risk = cloud.declaration(args("full-hll-risk"))
        self.assertEqual((risk["declared_comparison_cells"], risk["pairs"]), (14, 6))

    def test_two_update_wal_bound_is_symmetric_and_scoped(self):
        for workload in ("topk-collision-high", "topk-decay-one"):
            self.assertEqual(runner.bounds(workload, 1024, "source-v1"), (1048576, 512))
        self.assertLessEqual(2 * 125, 512)
        self.assertLessEqual(8 + 107 + 122, 1048576)
        self.assertIn("2 * 125 = 250", (HERE / "wal-bound-proof.md").read_text())
        self.assertEqual(runner.bounds("topk-matched", 1024, "source-v1"),
                         runner.bounds("topk-matched", 1024, "legacy"))

    def test_execute_trace_matches_36_declared_cells_without_subprocesses(self):
        study = cloud.Study.__new__(cloud.Study)
        study.a = args()
        study.report = {"inconclusive_cells": []}
        study.prepare = lambda: None
        study.checkpoint = lambda: None
        builds, smokes, cells = [], [], []

        def build(name, full=False):
            builds.append((name, full))
            return name

        def paired(label, control_name, control, candidate, workload, surface="native", mode="memory"):
            self.assertEqual((label, control_name, control, candidate),
                             ("full-topk-endpoints", "topk-cache", "topk-cache", "topk-endpoints"))
            cells.append((surface, mode, workload))
            return {"valid": True}

        study.build = build
        study.smoke = lambda label, manifest: smokes.append((label, manifest))
        study.paired = paired
        study.execute()
        self.assertEqual(builds, [("topk-cache", True), ("topk-endpoints", True)])
        self.assertEqual(smokes, [("control-topk-cache", "topk-cache"), ("topk-endpoints", "topk-endpoints")])
        self.assertEqual(cells, EXPECTED_CELLS)
        self.assertFalse(study.report["fixed_full_diagnostic"]["accepted"])

    def test_failed_aa_skips_only_that_ab(self):
        study = cloud.Study.__new__(cloud.Study)
        study.report = {"stages": []}
        study.checkpoint = lambda: None
        calls = []

        def cell(name, *unused, **flags):
            calls.append((name, flags))
            return {"name": name, "passed": "topk-decay-one" not in name, "valid": True}

        study.cell = cell
        result = study.paired("full-topk-endpoints", "topk-cache", "cache", "endpoints", "topk-decay-one")
        self.assertTrue(result["skipped"])
        self.assertEqual(len(calls), 1)
        self.assertTrue(study.paired("full-topk-endpoints", "topk-cache", "cache", "endpoints", "kv-get")["valid"])
        self.assertEqual(len(calls), 3)

    def test_plan_only_cannot_start_a_study_or_process(self):
        with tempfile.TemporaryDirectory(prefix="g-endpoints-plan-check-") as temporary:
            output = Path(temporary) / "plan"
            argv = ["cloud.py", "--repo", str(HERE.parents[2]), "--output", str(output),
                    "--phase", "full-topk-endpoints", "--wal-bound-profile", "source-v1",
                    "--budget-seconds", "3600"]
            with mock.patch.object(sys, "argv", argv), \
                 mock.patch.object(cloud, "Study", side_effect=AssertionError("plan constructed Study")), \
                 mock.patch.object(cloud.subprocess, "Popen", side_effect=AssertionError("plan spawned process")), \
                 contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(cloud.main(), 0)
            self.assertEqual(json.loads((output / "result.json").read_text())["status"], "planned_only")
            self.assertFalse((output / "commands").exists())
            frozen = json.loads((output / "harness-manifest.json").read_text())
            self.assertEqual(frozen["driver.rs"]["sha256"], cloud.DRIVER_SHA)
            self.assertIn("endpoints-contract.md", frozen)
            self.assertIn("endpoints_preflight.py", frozen)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    arguments = parser.parse_args()
    result = unittest.TextTestRunner(verbosity=2).run(unittest.defaultTestLoader.loadTestsFromTestCase(Contract))
    receipt = {"schema": "pr158.session-g.endpoints.preflight.v1", "passed": result.wasSuccessful(),
               "tests_run": result.testsRun, "failures": len(result.failures), "errors": len(result.errors),
               "builds_or_services_run": False, "not_performance": True, "frozen_920": FROZEN_920,
               "cloud_sha256": cloud.sha(HERE / "cloud.py"), "self_sha256": cloud.sha(Path(__file__)),
               "limitations": "Static source assertions and mocked scheduling only; no compiled product, "
                              "ELF, timing, reopen or hosted result is established by this receipt."}
    if arguments.output:
        arguments.output.parent.mkdir(parents=True, exist_ok=True)
        cloud.save(arguments.output, receipt)
    print(json.dumps(receipt))
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
