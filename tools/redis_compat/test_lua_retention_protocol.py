"""Lightweight acceptance and negative controls for the new idle-memory gate."""

import copy
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path
import tempfile
import unittest

from lua_retention_gate import idle_aa_decision
from lua_retention_ci import run_studies
from lua_remote_ci import warm_catalog_aa_decision
from lua_retention_analyze import memory_proof, response, state_proof


PROTOCOL = json.loads(Path(__file__).with_name("retention_protocol.json").read_text())


def passing_summary():
    return {"schema": "pr158.lua-retention-idle-analysis.v1", "valid": True, "comparison": "A/A",
        "planned_cells": 24, "observed_cells": 24,
        "cases": [{"path": path, "valid": True, "attribution_offset_ms": 500,
            "pairs": [{"block": block, "valid": True, "attribution_offset_ms": 500,
                "parent": {"rss_kib": 10000, "pss_kib": 8000},
                "peer": {"rss_kib": 10000, "pss_kib": 8000}}
                for block in range(6)]} for path in ("embedded", "tcp")]}


class RetentionProtocolControls(unittest.TestCase):
    def test_raw_memory_and_resp_proofs_reject_changed_or_trailing_data(self):
        value = {"pid": 123, "source": "/proc/123/smaps_rollup", "rss_kib": 100,
            "pss_kib": 75, "raw": "0000-ffff ---p [rollup]\nRss:                 100 kB\nPss:                  75 kB\n"}
        self.assertEqual(memory_proof(value, 123), {"rss_kib": 100, "pss_kib": 75})
        changed = copy.deepcopy(value); changed["pss_kib"] = 74
        with self.assertRaises(ValueError):
            memory_proof(changed, 123)
        with self.assertRaises(ValueError):
            memory_proof(value, 456)
        self.assertEqual(response("*2\r\n:16\r\n+no-writes\r\n"), [16, ("simple", b"no-writes")])
        with self.assertRaises(ValueError):
            response(":16\r\n:17\r\n")

    def test_public_roster_proof_parses_real_resp2_flag_shapes(self):
        def encode(value):
            if value is None:
                return "$-1\r\n"
            if type(value) is int:
                return f":{value}\r\n"
            if isinstance(value, tuple):
                return "+" + value[1] + "\r\n"
            if isinstance(value, list):
                return f"*{len(value)}\r\n" + "".join(map(encode, value))
            return f"${len(value)}\r\n{value}\r\n"
        roster = [["library_name", f"pr158_d_retained_library_{index:02}", "engine", "LUA",
            "functions", [["name", f"pr158_d_retained_function_{index:02}", "description", None,
                "flags", [("simple", "no-writes")]]]] for index in range(16)]
        stats = ["running_script", None, "engines", ["LUA", ["libraries_count", 16, "functions_count", 16]]]
        value = {"verified": True, "libraries": 16, "functions": 16, "running_function": False,
            "list_resp2": encode(roster), "stats_resp2": encode(stats)}
        state_proof(value, 16)
        roster[15][1] = roster[0][1]
        value["list_resp2"] = encode(roster)
        with self.assertRaises(ValueError):
            state_proof(value, 16)

    def test_both_paths_and_both_metrics_pass_before_idle_ab(self):
        result = idle_aa_decision(passing_summary(), PROTOCOL)
        self.assertTrue(result["ab_allowed"])
        self.assertEqual(result["aa_cells"], 24)

    def test_one_bad_path_metric_stops_all_idle_ab(self):
        summary = passing_summary()
        for pair in summary["cases"][1]["pairs"]:
            pair["peer"]["pss_kib"] = 8401
        decision = idle_aa_decision(summary, PROTOCOL)
        self.assertFalse(decision["ab_allowed"])
        self.assertTrue(decision["cases"][0]["passed"])
        self.assertTrue(decision["cases"][1]["metrics"]["rss_kib"]["passed"])
        self.assertFalse(decision["cases"][1]["metrics"]["pss_kib"]["passed"])

    def test_gate_uses_all_six_ratios_and_preserves_adverse_outliers(self):
        summary = passing_summary()
        ratios = [0.99, 1.01, 0.98, 1.02, 0.1, 10.0]
        for pair, ratio in zip(summary["cases"][0]["pairs"], ratios):
            pair["peer"]["pss_kib"] = 8000 * ratio
        result = idle_aa_decision(summary, PROTOCOL)
        self.assertEqual(result["cases"][0]["metrics"]["pss_kib"]["ratios_peer_over_parent"], ratios)
        self.assertEqual(result["cases"][0]["metrics"]["pss_kib"]["median_peer_over_parent"], 1.0)

    def test_invalid_missing_duplicate_or_hot_panel_is_not_idle_calibration(self):
        variants = []
        value = passing_summary(); value["valid"] = False; variants.append(value)
        value = passing_summary(); value["observed_cells"] = 23; variants.append(value)
        value = passing_summary(); value["cases"].pop(); variants.append(value)
        value = passing_summary(); value["cases"][1]["path"] = "embedded"; variants.append(value)
        value = passing_summary(); value["cases"][1]["pairs"][-1]["block"] = 0; variants.append(value)
        value = passing_summary(); value["cases"][0]["pairs"][0]["valid"] = False; variants.append(value)
        value = passing_summary(); value["schema"] = "pr158.lua-paired-analysis.v1"; variants.append(value)
        value = passing_summary(); value["comparison"] = "A/B"; variants.append(value)
        for index, value in enumerate(variants):
            with self.subTest(index=index), self.assertRaises(ValueError):
                idle_aa_decision(value, PROTOCOL)

    def test_auxiliary_snapshots_or_wider_bounds_cannot_replace_500ms_gate(self):
        for offset in (0, 100):
            summary = passing_summary()
            summary["cases"][0]["pairs"][0]["attribution_offset_ms"] = offset
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                idle_aa_decision(summary, PROTOCOL)
        protocol = copy.deepcopy(PROTOCOL)
        protocol["idle"]["aa_bounds_peer_over_parent"]["pss_kib"] = [0.90, 1.10]
        with self.assertRaises(ValueError):
            idle_aa_decision(passing_summary(), protocol)

    def test_zero_boolean_nan_and_negative_memory_are_rejected(self):
        for value in (0, True, float("nan"), float("inf"), -1):
            summary = passing_summary()
            summary["cases"][0]["pairs"][0]["parent"]["pss_kib"] = value
            with self.subTest(value=value), self.assertRaises(ValueError):
                idle_aa_decision(summary, PROTOCOL)

    def test_hot_contract_retains_original_thresholds_and_ten_cases(self):
        protocol = {**PROTOCOL, **PROTOCOL["hot"]}
        cases = []
        for path in protocol["paths"]:
            for workload in protocol["workloads"]:
                cases.append({"path": path, "mode": "memory", "workload": workload,
                    "catalog_state": "as-is", "valid": True,
                    "aa_attribution_gate": {"passed": True, "panel_valid": True,
                        "metrics": {metric: {"lower": bounds[0], "upper": bounds[1],
                            "median_peer_over_parent": 1.0, "passed": True}
                            for metric, bounds in protocol["aa_bounds_peer_over_parent"].items()}}})
        summary = {"valid": True, "panels": [{"comparison": "A/A", "valid": True,
            "catalog_state": "as-is", "planned_cells": 120, "observed_cells": 120, "cases": cases}]}
        self.assertTrue(warm_catalog_aa_decision(summary, protocol)["ab_allowed"])
        gate = cases[-1]["aa_attribution_gate"]
        gate["metrics"]["cpu_ns_per_op"].update(median_peer_over_parent=1.050001, passed=False)
        gate["passed"] = False
        self.assertFalse(warm_catalog_aa_decision(summary, protocol)["ab_allowed"])

    def simulate_studies(self, hot_pass=True, idle_pass=True, fail_at=None):
        recorded = []
        with tempfile.TemporaryDirectory(prefix="retention-tool-control-") as raw:
            base = Path(raw)
            manifest = {"builds": {role: {"executables": {
                kind: {"path": str(base / role / kind)} for kind in ("driver", "server")}}
                for role in ("parent", "candidate")}}
            def run(name, command, cwd):
                recorded.append(name)
                if name == fail_at:
                    raise RuntimeError("injected tool-control failure")
                if name.endswith("-analysis"):
                    output = Path(command[command.index("--output") + 1])
                    output.mkdir(parents=True)
                    summary = passing_summary() if "idle" in name else {"valid": True}
                    if "idle" in name and not idle_pass:
                        for pair in summary["cases"][0]["pairs"]:
                            pair["peer"]["rss_kib"] = 12000
                    (output / "summary.json").write_text(json.dumps(summary))
            def hot_gate(summary, protocol):
                return {"ab_allowed": hot_pass, "passed": hot_pass}
            try:
                result = run_studies(protocol=PROTOCOL, manifest=manifest,
                    out=base / "out", work=base / "work", common=base / "common",
                    lock_path=base / "lock", lock_fd=77, server_cpus="0", driver_cpus="1",
                    run=run, save=lambda: None, check_binaries=lambda: None, hot_gate=hot_gate)
            except RuntimeError:
                return recorded, None
            return recorded, result

    def test_hot_aa_failure_does_not_start_hot_ab_or_block_independent_idle(self):
        recorded, result = self.simulate_studies(hot_pass=False)
        self.assertNotIn("retention-hot-ab-panel", recorded)
        self.assertIn("retention-idle-ab-panel", recorded)
        self.assertEqual(result["studies"]["hot"]["status"], "inconclusive")
        self.assertFalse(result["studies"]["hot"]["ab_started"])
        self.assertEqual(result["studies"]["idle"]["status"], "complete")

    def test_idle_aa_failure_never_borrows_a_passing_hot_calibration(self):
        recorded, result = self.simulate_studies(idle_pass=False)
        self.assertIn("retention-hot-ab-panel", recorded)
        self.assertNotIn("retention-idle-ab-panel", recorded)
        self.assertEqual(result["studies"]["idle"]["status"], "inconclusive")
        self.assertFalse(result["studies"]["idle"]["ab_started"])

    def real_runner_stub(self, row, workload):
        # Exercise the actual runner's transport and progress branch only.
        # The stub does not satisfy the product analyzer and no product ELF,
        # library, server or real performance observation is involved.
        with tempfile.TemporaryDirectory(prefix="retention-runner-control-") as raw:
            root = Path(raw)
            driver = root / "driver.py"
            driver.write_text(f"#!{sys.executable}\nimport json\nprint(json.dumps({row!r}))\n")
            driver.chmod(0o755)
            cpu = str(min(os.sched_getaffinity(0)))
            command = [sys.executable, str(Path(__file__).with_name("lua_research.py")),
                "--parent-driver", str(driver), "--output", str(root / "panel"),
                "--data-root", str(root / "data"), "--lock", str(root / "control.lock"),
                "--blocks", "1", "--paths", "embedded", "--modes", "memory",
                "--workloads", workload, "--server-cpus", cpu, "--driver-cpus", cpu, "--aa"]
            env = {**os.environ, "PYTHONDONTWRITEBYTECODE": "1"}
            result = subprocess.run(command, capture_output=True, text=True, env=env, timeout=30)
            records = [json.loads(line) for line in (root / "panel/runs.jsonl").read_text().splitlines()]
            failures = [json.loads(path.read_text()) for path in (root / "panel").glob("cell-*/failure.json")]
            complete = (root / "panel/complete.json").exists()
            return result, records, failures, complete

    @unittest.skipUnless(sys.platform.startswith("linux") and hasattr(os, "sched_getaffinity")
        and shutil.which("taskset"), "actual runner uses Linux affinity and /proc")
    def test_actual_runner_accepts_idle_shape_without_fabricating_hot_metrics(self):
        row = {"schema": "pr158.lua-retention-idle.v1", "status": "ok",
            "calls": [{} for _ in range(16)], "snapshots": [{} for _ in range(3)]}
        result, records, failures, complete = self.real_runner_stub(row, "fcall_retention_idle")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(records), 2)
        self.assertTrue(all(record["result"] == row for record in records))
        self.assertEqual(failures, [])
        self.assertTrue(complete)
        progress = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(len(progress), 2)
        for item in progress:
            self.assertEqual(item["fill_calls"], 16)
            self.assertEqual(item["idle_snapshots"], 3)
            self.assertFalse({"samples", "throughput", "p99_us", "cpu_ns_per_op"} & item.keys())

    @unittest.skipUnless(sys.platform.startswith("linux") and hasattr(os, "sched_getaffinity")
        and shutil.which("taskset"), "actual runner uses Linux affinity and /proc")
    def test_actual_runner_preserves_hot_progress_and_full_raw_row(self):
        row = {"schema": "pr158.lua-path-bench.v1", "status": "ok", "samples": 17,
            "commands_per_second": 23.0, "p99_us": 29.0, "cpu_ns_per_op": 31.0}
        result, records, failures, complete = self.real_runner_stub(row, "get")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(records), 2)
        self.assertTrue(all(record["result"] == row for record in records))
        self.assertEqual(failures, [])
        self.assertTrue(complete)
        progress = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(len(progress), 2)
        for item in progress:
            self.assertEqual({key: item[key] for key in ("samples", "throughput", "p99_us", "cpu_ns_per_op")},
                {"samples": 17, "throughput": 23.0, "p99_us": 29.0, "cpu_ns_per_op": 31.0})
            self.assertFalse({"fill_calls", "idle_snapshots"} & item.keys())

    @unittest.skipUnless(sys.platform.startswith("linux") and hasattr(os, "sched_getaffinity")
        and shutil.which("taskset"), "actual runner uses Linux affinity and /proc")
    def test_actual_runner_rejects_wrong_idle_schema_and_stops_without_retry(self):
        row = {"schema": "wrong-schema", "status": "ok", "calls": [], "snapshots": []}
        result, records, failures, complete = self.real_runner_stub(row, "fcall_retention_idle")
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(len(records), 1)
        self.assertEqual(records[0]["result"], row)
        self.assertEqual(len(failures), 1)
        self.assertIn("wrong observation schema", failures[0]["error"])
        self.assertFalse(complete)

    def test_execution_or_analysis_error_stops_every_later_panel_without_retry(self):
        for stage in ("retention-hot-aa-panel", "retention-hot-aa-analysis", "retention-idle-aa-panel"):
            recorded, result = self.simulate_studies(fail_at=stage)
            self.assertIsNone(result)
            self.assertEqual(recorded[-1], stage)
            self.assertEqual(recorded.count(stage), 1)


if __name__ == "__main__":
    unittest.main()
