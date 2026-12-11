#!/usr/bin/env python3
"""Pure/static restored-HLL contract checks; never build or start a server."""
import argparse
import contextlib
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import random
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


cloud = load("g_restored_cloud", HERE / "cloud.py")
runner = load("g_restored_runner", HERE / "run.py")
FROZEN_920 = {
    "pr158_session_g/build.py": "c3577a8211c827d16c3d690f6cdce2ef0a1165a05efd6859e980fa1b4eca6e5b",
    "pr158_session_g/run.py": "061b30fc74c817b4c05b3cb70094d83dcded23d2a6ada03f2692c6c5b0a74aea",
    "pr158_session_g/durability.py": "4e0c631003f41bf399bf40adf7a5f38e000656c076aab8e1c57e4c186e5960f9",
    "pr158_session_g/driver.rs": "1068c4c3392a9737c6031b34d447265da477571333227a1b0c9080e6bca0ca15",
    "pr158_session_g/wal-bound-proof.md": "8a0ae4665b622d9ebd5ee7a843767aaac6dbbe2994e08fe00ac6a104cdd231b5",
    "pr158_performance/run.py": "47353f98fddb3335b6b968111ab6a198772384f19a33133f3782be4b2b3a8820",
}


def args(phase=cloud.RESTORED_PHASE, **extra):
    return SimpleNamespace(phase=phase, candidates=list(cloud.NATIVE_CANDIDATES),
                           budget_seconds=6600, build_timeout=1200,
                           wal_bound_profile="source-v1", **extra)


class Contract(unittest.TestCase):
    def test_only_two_declared_source_diffs(self):
        self.assertEqual(cloud.RECIPES[cloud.RESTORED_NAME], [
            ("3207c15d75d926846fde6d3e368d4de81a4dca3d",
             "e87f0f643264cc73960f729c7283587175644a1e", [
                 "src/native/hyperloglog.rs", "src/native/hyperloglog/tests.rs",
                 "src/native/hyperloglog/tests/parent_3207.rs"]),
            ("e87f0f643264cc73960f729c7283587175644a1e",
             "ba452da7de0f9959eac6b16e0ad019e5a9db978c", ["src/native/hyperloglog.rs"]),
        ])
        self.assertEqual(cloud.HLL_RESTORED_TREE, "e399d60829eb279e599f36b8b8dfb005f31b82fc")

    def test_driver_runner_build_and_wal_proof_stay_frozen(self):
        for path, expected in FROZEN_920.items():
            with self.subTest(path=path):
                self.assertEqual(hashlib.sha256((HERE.parent / path).read_bytes()).hexdigest(), expected)

    def test_all_33_cells_share_the_six_pair_contract(self):
        declared = cloud.declaration(args())
        expected = []
        for surface in ("native", "commands", "tcp"):
            expected += [(surface, "memory", workload) for workload in (
                "hll-cached-dense", "hll-cached-sparse", "hll-refresh", "hll-pfadd-existing",
                "hll-missing", "kv-get", "kv-set")]
            expected += [(surface, mode, workload) for mode in ("write", "sync")
                         for workload in ("hll-refresh", "kv-set")]
        self.assertEqual(declared["restored_hll_followup"]["cells_in_order"], expected)
        self.assertEqual(len(set(expected)), 33)
        self.assertEqual(declared["declared_comparison_cells"], 33)
        self.assertEqual(declared["pairs"], 6)
        self.assertEqual(declared["window_ms"], {"aa": 1000, "ab": 3000})
        self.assertEqual(declared["candidate_order"], ["hll-restored"])
        self.assertEqual(declared["control"], {"hll-restored": "baseline"})
        rng, observed = random.Random(15807), []
        for _ in range(6):
            cells, roles = [0], ["control", "candidate"]
            rng.shuffle(cells)
            rng.shuffle(roles)
            observed.append(roles)
        self.assertEqual(declared["schedule_per_cell"], observed)
        self.assertEqual(sum(row[0] == "candidate" for row in observed), 3)

    def test_total_budget_does_not_promise_slowest_window_completion(self):
        declared = cloud.declaration(args())
        resource = declared["restored_resource_contract"]
        self.assertEqual(resource["measurement_invocations_if_all_aa_pass"], 33 * 6 * 2 * 2)
        self.assertEqual(resource["requested_measurement_intervals_seconds"], 33 * 6 * 2 * (1 + 3))
        self.assertEqual(resource["sum_of_per_invocation_max_ms_seconds"], 33 * 6 * 2 * 2 * 15)
        self.assertEqual(resource["total_study_limit_seconds"], 6600)
        self.assertLess(6600, resource["sum_of_per_invocation_max_ms_seconds"])
        self.assertEqual(declared["caps"], {"cell_max_ms": 15000, "wal_mib": 512,
                         "job_seconds": 6600, "one_build_seconds": 1200, "wal_bound_profile": "source-v1"})

    def test_existing_phase_panels_and_windows_do_not_expand(self):
        self.assertEqual(cloud.NATIVE_CANDIDATES,
                         ("topk-cache", "twa", "gorilla", "capacity", "topk-zero", "hll"))
        for phase, count in (("native-screen", 37), ("full-topk-zero", 30), ("full-hll", 33),
                             ("full-topk-cache", 30), ("full-twa", 30), ("full-capacity", 30)):
            with self.subTest(phase=phase):
                declared = cloud.declaration(args(phase))
                self.assertEqual(declared["declared_comparison_cells"], count)
                self.assertEqual(declared["pairs"], 4)
                self.assertEqual(declared["window_ms"], {"aa": 1000, "ab": 1500})
                self.assertNotIn("hll-restored", declared["candidate_order"])
        risk = cloud.declaration(args("full-hll-risk"))
        self.assertEqual((risk["declared_comparison_cells"], risk["pairs"]), (14, 6))
        self.assertEqual(risk["window_ms"], {"aa": 1000, "ab": 3000})
        self.assertEqual(risk["candidate_order"], ["hll"])

    def test_source_v1_caps_remain_symmetric_and_finite(self):
        for workload in ("hll-refresh", "kv-set"):
            with self.subTest(workload=workload):
                setup, batch = runner.bounds(workload, 1024, "source-v1")
                self.assertEqual((setup, batch), (1048576, 256))
                self.assertEqual((512 * 1024 * 1024 - setup - 4 * batch) // batch, 2093052)
        self.assertEqual(runner.bounds("hll-cached-dense", 1024, "source-v1"),
                         runner.bounds("hll-cached-dense", 1024, "legacy"))

    def test_execute_trace_matches_declared_cells_without_running_subprocesses(self):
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
                             ("full-hll-restored", "baseline", "baseline", "hll-restored"))
            cells.append((surface, mode, workload))
            return {"valid": True}

        study.build = build
        study.smoke = lambda label, manifest: smokes.append((label, manifest))
        study.paired = paired
        study.execute()
        self.assertEqual(builds, [("baseline", True), ("hll-restored", True)])
        self.assertEqual(smokes, [("control-baseline", "baseline"), ("hll-restored", "hll-restored")])
        self.assertEqual(cells, cloud.RESTORED_CELLS)
        self.assertFalse(study.report["fixed_full_diagnostic"]["accepted"])

    def test_failed_aa_skips_only_its_ab(self):
        study = cloud.Study.__new__(cloud.Study)
        study.report = {"stages": []}
        study.checkpoint = lambda: None
        calls = []

        def cell(name, *unused, **flags):
            calls.append((name, flags))
            return {"name": name, "passed": "hll-missing" not in name, "valid": True}

        study.cell = cell
        skipped = study.paired("full-hll-restored", "baseline", "baseline", "hll-restored", "hll-missing")
        self.assertTrue(skipped["skipped"])
        self.assertEqual(len(calls), 1)
        self.assertTrue(calls[0][1]["aa"])
        next_cell = study.paired("full-hll-restored", "baseline", "baseline", "hll-restored", "kv-get")
        self.assertTrue(next_cell["valid"])
        self.assertEqual(len(calls), 3)
        self.assertTrue(calls[-1][0].startswith("ab-"))

    def test_actual_cell_arguments_keep_existing_timeouts(self):
        class Captured(Exception):
            pass

        study = cloud.Study.__new__(cloud.Study)
        study.a = args(output=Path("unused-output"))
        study.harness = HERE
        study.server_cpu, study.client_cpu = 0, 1
        study.report = {"stages": []}
        study.env = {}
        study.checkpoint = lambda: None
        calls = []

        def capture(*call):
            calls.append(call)
            raise Captured

        study.commands = SimpleNamespace(run=capture)
        for aa, smoke, expected_ms, expected_blocks in ((True, False, 1000, 6), (False, False, 3000, 6),
                                                       (False, True, 1, 1)):
            with self.assertRaises(Captured):
                study.cell("capture", "baseline", "restored", "hll-refresh", "tcp", "write", aa, smoke)
            command = calls[-1][1]
            self.assertEqual(command[command.index("--ms") + 1], expected_ms)
            self.assertEqual(command[command.index("--blocks") + 1], expected_blocks)
            self.assertEqual(command[command.index("--max-ms") + 1], 15000)
            self.assertEqual(command[command.index("--timeout") + 1], 90)
            self.assertEqual(command[command.index("--wal-bound-profile") + 1], "source-v1")
            self.assertEqual(calls[-1][3], 240)

    def test_plan_only_cannot_construct_study_or_spawn_a_process(self):
        with tempfile.TemporaryDirectory(prefix="g-hll-plan-check-") as temporary:
            output = Path(temporary) / "plan"
            argv = ["cloud.py", "--repo", str(HERE.parents[2]), "--output", str(output),
                    "--phase", "full-hll-restored", "--wal-bound-profile", "source-v1"]
            with mock.patch.object(sys, "argv", argv), \
                 mock.patch.object(cloud, "Study", side_effect=AssertionError("plan constructed Study")), \
                 mock.patch.object(cloud.subprocess, "Popen", side_effect=AssertionError("plan spawned process")), \
                 contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(cloud.main(), 0)
            self.assertEqual(json.loads((output / "result.json").read_text())["status"], "planned_only")
            self.assertFalse((output / "commands").exists())
            frozen = json.loads((output / "harness-manifest.json").read_text())
            self.assertEqual(frozen["driver.rs"]["sha256"], cloud.DRIVER_SHA)
            self.assertIn("restored-contract.md", frozen)
            self.assertIn("restored_preflight.py", frozen)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    arguments = parser.parse_args()
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(Contract)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    receipt = {"schema": "pr158.session-g.restored-hll.preflight.v1", "passed": result.wasSuccessful(),
               "tests_run": result.testsRun, "failures": len(result.failures), "errors": len(result.errors),
               "builds_or_services_run": False, "not_performance": True, "frozen_920": FROZEN_920,
               "cloud_sha256": cloud.sha(HERE / "cloud.py"), "self_sha256": cloud.sha(Path(__file__)),
               "limitations": "Static assertions and mocked scheduling only; no compiled source, ELF, timing, "
                              "reopen or hosted-run result is established by this receipt."}
    if arguments.output:
        arguments.output.parent.mkdir(parents=True, exist_ok=True)
        cloud.save(arguments.output, receipt)
    print(json.dumps(receipt))
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    raise SystemExit(main())
