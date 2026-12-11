#!/usr/bin/env python3
"""Synthetic evidence controls only: no database, compiler or performance run."""
import copy
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from lua_cache_analyze import (
    audit, cases, expected_kinds, identities, load_protocol, paired, phase_names,
    plan, step_counts, validate_result,
)


PROTOCOL = Path(__file__).with_name("cache_protocol.json")


def memory(path):
    value = {"rss_kib": 10000, "pss_kib": 9000, "threads": 2}
    return {"driver": value, "server": copy.deepcopy(value) if path == "tcp" else None}


def clocks(path, driver_before, driver_after, server_before=0, server_after=0):
    driver = driver_after - driver_before
    server = server_after - server_before if path == "tcp" else None
    return {"driver_before_ns": driver_before, "driver_after_ns": driver_after,
            "driver_ns": driver, "server_before_ns": server_before if path == "tcp" else None,
            "server_after_ns": server_after if path == "tcp" else None,
            "server_ns": server, "total_ns": driver + (server or 0)}


def server(pid, start, wall):
    return {"pid": pid, "status": "closed", "normal_shutdown": True, "exit_code": 0,
            "shutdown_eof": True, "shutdown_reply_hex": "", "exit_before_shutdown": None,
            "before_spawn_ns": start, "after_spawn_ns": start + 1, "ready_ns": start + 10,
            "before_shutdown_ns": start + wall - 10, "closed_ns": start + wall,
            "spawn_to_public_ready_ns": 10, "shutdown_ns": 10,
            "ping_reply_hex": b"+PONG\r\n".hex()}


def row(p, path="embedded", mode="memory", workload="cache_hot", measured=10000):
    phases = []
    driver, target = 1000, 2000
    total_lua = 0
    for name in phase_names(path, mode, workload):
        inventory = expected_kinds(name, workload, measured, p)
        count = sum(inventory.values())
        lua = inventory.get("eval", 0) + inventory.get("evalsha", 0)
        total_lua += lua
        elapsed = max(10000, count * 1000)
        if name == "measure":
            elapsed = 5_000_000_000
        elif name == "history_idle":
            elapsed = 500_000_000
        end_driver, end_target = driver + max(1, count * 100), target + max(1, count * 50)
        phases.append({"name": name, "wall_ns": elapsed, "commands": count,
                       "successful_lua_commands": lua,
                       "kinds": {kind: {"samples": amount, "checked_replies": amount,
                                        "histogram_ns": [[100, amount]]}
                                 for kind, amount in inventory.items()},
                       "cpu": clocks(path, driver, end_driver, target, end_target),
                       "memory_before": memory(path), "memory_after": memory(path),
                       "retained_samples_bytes": count * 16})
        driver, target = end_driver + 1, end_target + 1
    ordinary = workload in ("cache_get", "cache_get_catalog")
    final = p["ordinary_value"] if ordinary else str(total_lua)
    total_wall = sum(value["wall_ns"] for value in phases) + 1_000_000
    result = {"schema": "pr158.lua-cache-bench.v1", "status": "ok", "path": path,
              "mode": mode, "workload": workload, "protocol": "RESP2",
              "requested_seconds": 5, "requested_min_commands": 10000,
              "warmup_commands": 32, "cold_commands": 1, "seed": 15806,
              "all_replies_verified": True, "pids": {"driver": 43, "server": 42 if path == "tcp" else None},
              "connection_info_commands": 1 if path == "tcp" else 0,
              "catalog_verified": workload == "cache_get_catalog",
              "phases": phases, "expected_counter": None if ordinary else total_lua,
              "final_nonce": None if ordinary else total_lua, "final_value": final,
              "native_final_value_verified": path == "embedded",
              "reopen_verified": path == "embedded" and mode != "memory",
              "lifecycle": {"wall_ns": total_wall, "cpu": clocks(path, 999, driver + 1, 1999, target + 1),
                            "memory_before": memory(path), "memory_after": memory(path)}}
    result_row = {"cell": 0, "block": 0, "role": "parent", "path": path, "mode": mode,
                  "workload": workload, "status": "ok", "result": result,
                  "server": server(42, 10, total_wall + 1000) if path == "tcp" else None,
                  "reopen": None,
                  "cell_lifecycle": {"wall_ns": total_wall + 1_000_000,
                                     "children_cpu_before": {"user_seconds": 0.0, "system_seconds": 0.0},
                                     "children_cpu_after": {"user_seconds": 1.0, "system_seconds": 0.5},
                                     "parent_cpu_before_ns": 100, "parent_cpu_after_ns": 200}}
    if path == "tcp" and mode != "memory":
        raw = f"${len(final)}\r\n{final}\r\n".encode().hex()
        result_row["reopen"] = {"verified": True, "reply_hex": raw,
                                "server": server(44, total_wall + 2000, 1000),
                                "result": {"schema": "pr158.lua-cache-reopen.v1", "status": "ok",
                                           "path": "tcp", "mode": mode, "expected_counter": total_lua,
                                           "observed_counter": total_lua, "public_get_verified": True,
                                           "reply_hex": raw}}
    return result_row


def identity(p, role="parent"):
    runtime = {key: {"features": features, "profile": {"opt_level": "3"}}
               for key, features in p["required_actual_features"].items()}
    libraries = {key: {"path": key, "sha256": "4" * 64, "bytes": 100}
                 for key in runtime}
    executed = [{"target": target, "name": name, "passed": True, "listed": [name],
                 "artifact": {"features": p["required_actual_features"]["nazo-state-server"],
                              "profile": {"opt_level": "3"}},
                 "codegen": {"synthetic_control": True}, "sha256": "2" * 64,
                 "stdout_sha256": "3" * 64} for target, name in p["common_oracles"].items()]
    return {"commit": p[role + "_commit"], "tree": p[role + "_tree"],
            "features_requested": p["explicit_features"], "profile_environment": p["profile"],
            "sources_unchanged": True,
            "common_driver_sources": {"lua_path_bench.rs": "1" * 64, "lua_path_bench/cache.rs": "5" * 64},
            "executables": {"driver": {"sha256": "6" * 64}, "server": {"sha256": "7" * 64}},
            "full_feature_verification": runtime, "runtime_libraries": libraries,
            "cache_oracles": {"executed": executed, "runtime_features_profiles": copy.deepcopy(runtime),
                              "runtime_libraries": copy.deepcopy(libraries),
                              "runtime_libraries_match_measured_product": True}}


class ProtocolControls(unittest.TestCase):
    def setUp(self):
        self.p = load_protocol(PROTOCOL)

    def test_32_cases_and_384_balanced_observations(self):
        self.assertEqual(len(cases(self.p)), 32)
        schedule = plan(self.p)
        self.assertEqual(len(schedule), 384)
        self.assertEqual([value["cell"] for value in schedule], list(range(384)))
        for case in cases(self.p):
            matching = [value for value in schedule if all(value[key] == item for key, item in case.items())]
            self.assertEqual(len(matching), 12)
            self.assertEqual(sum(value["role"] == "parent" for value in matching[::2]), 3)

    def test_no_unfrozen_or_weakened_protocol(self):
        for key, value in (("parent_commit", "UNFROZEN_SHAS"), ("candidate_commit", "0" * 40),
                           ("seconds_per_cell", 1), ("min_samples_per_cell", 1000),
                           ("case_count", 24), ("blocks_per_panel", 3), ("seed", 15805),
                           ("aa_all_panels_before_ab", False), ("p99_min_samples_reporting_floor", 1000)):
            with self.subTest(key=key), tempfile.TemporaryDirectory() as folder:
                protocol = copy.deepcopy(self.p)
                protocol[key] = value
                path = Path(folder) / "protocol.json"
                path.write_text(json.dumps(protocol))
                with self.assertRaises(ValueError):
                    load_protocol(path)

    def test_duplicate_json_key_rejected(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "protocol.json"
            path.write_text('{"schema":1,"schema":2}')
            with self.assertRaises(ValueError):
                load_protocol(path)

    def test_probe_phase_boundary_counts_independent(self):
        self.assertEqual(step_counts("cache_probe", 0, 1), {"evalsha": 1})
        self.assertEqual(step_counts("cache_probe", 1, 32),
                         {"evalsha": 5, "exists_hit": 6, "evalsha_miss": 11, "eval": 5, "exists_miss": 5})
        self.assertEqual(step_counts("cache_probe", 33, 10000),
                         {"evalsha": 1667, "exists_hit": 1666, "evalsha_miss": 3333, "eval": 1667, "exists_miss": 1667})


class EvidenceControls(unittest.TestCase):
    def setUp(self):
        self.p = load_protocol(PROTOCOL)

    def rejected(self, value):
        with self.assertRaises((ValueError, KeyError)):
            validate_result(value, self.p)

    def measure(self, value):
        return next(phase for phase in value["result"]["phases"] if phase["name"] == "measure")

    def test_complete_synthetic_matrix(self):
        for case in cases(self.p):
            with self.subTest(case=case):
                audited = validate_result(row(self.p, **case), self.p)
                self.assertEqual(audited["measured_public_commands"], 10000)

    def test_probe_lua_and_public_denominators_differ(self):
        result = validate_result(row(self.p, workload="cache_probe"), self.p)
        self.assertEqual(result["terminal_counter"], 3845)
        self.assertEqual(result["measured_successful_lua_commands"], 3334)
        self.assertGreater(result["metrics"]["all_public_work_cpu_ns_per_successful_lua"],
                           result["metrics"]["cpu_ns_per_public_command"])

    def test_probe_subclasses_do_not_inherit_overall_p99_gate(self):
        result = validate_result(row(self.p, workload="cache_probe"), self.p)["phases"]["measure"]
        self.assertTrue(result["p99_sample_count_gate"])
        self.assertTrue(all(not value["p99_sample_count_gate"] for value in result["kinds"].values()))

    def test_histogram_tail_omission_rejected(self):
        value = row(self.p)
        self.measure(value)["kinds"]["evalsha"]["histogram_ns"][0][1] -= 1
        self.rejected(value)

    def test_nearest_rank_uses_all_bins(self):
        value = row(self.p)
        self.measure(value)["kinds"]["evalsha"]["histogram_ns"] = [[100, 9900], [1000, 100]]
        measured = validate_result(value, self.p)["phases"]["measure"]
        self.assertEqual(measured["p99_us"], 0.1)
        self.assertEqual(measured["max_us"], 1.0)

    def test_histogram_duplicate_bin_rejected(self):
        value = row(self.p)
        self.measure(value)["kinds"]["evalsha"]["histogram_ns"] = [[100, 5000], [100, 5000]]
        self.rejected(value)

    def test_histogram_integer_nanoseconds_required(self):
        value = row(self.p)
        self.measure(value)["kinds"]["evalsha"]["histogram_ns"][0][0] = 100.5
        self.rejected(value)

    def test_latency_sum_cannot_exceed_window(self):
        value = row(self.p)
        self.measure(value)["kinds"]["evalsha"]["histogram_ns"] = [[1_000_000, 10000]]
        self.rejected(value)

    def test_unchecked_reply_rejected(self):
        value = row(self.p)
        self.measure(value)["kinds"]["evalsha"]["checked_replies"] -= 1
        self.rejected(value)

    def test_short_window_rejected(self):
        value = row(self.p)
        self.measure(value)["wall_ns"] = 4_999_999_999
        self.rejected(value)

    def test_small_sample_window_rejected(self):
        self.rejected(row(self.p, measured=9999))

    def test_final_counter_cannot_omit_preload(self):
        value = row(self.p, workload="cache_mixed")
        value["result"]["expected_counter"] -= 500
        self.rejected(value)

    def test_final_nonce_independently_checked(self):
        value = row(self.p)
        value["result"]["final_nonce"] += 1
        self.rejected(value)

    def test_script_load_cannot_count_as_successful_lua(self):
        value = row(self.p, workload="cache_pinned3585")
        next(item for item in value["result"]["phases"] if item["name"] == "preload")["successful_lua_commands"] = 3585
        self.rejected(value)

    def test_probe_cannot_collapse_misses_into_hits(self):
        value = row(self.p, workload="cache_probe")
        kinds = self.measure(value)["kinds"]
        kinds["exists_hit"], kinds["exists_miss"] = kinds["exists_miss"], kinds["exists_hit"]
        self.rejected(value)

    def test_history_cannot_skip_idle_or_refill(self):
        for name in ("history_idle", "history_refill", "history_flush"):
            value = row(self.p, workload="cache_history")
            value["result"]["phases"] = [item for item in value["result"]["phases"] if item["name"] != name]
            self.rejected(value)

    def test_history_idle_cannot_be_shortened(self):
        value = row(self.p, workload="cache_history")
        next(item for item in value["result"]["phases"] if item["name"] == "history_idle")["wall_ns"] = 499_999_999
        self.rejected(value)

    def test_history_counter_accounts_for_all_waves(self):
        result = validate_result(row(self.p, workload="cache_history"), self.p)
        self.assertEqual(result["terminal_counter"], 11534)

    def test_cpu_raw_delta_checked(self):
        value = row(self.p)
        self.measure(value)["cpu"]["driver_ns"] += 1
        self.rejected(value)

    def test_embedded_cpu_cannot_be_counted_twice(self):
        value = row(self.p)
        self.measure(value)["cpu"]["total_ns"] *= 2
        self.rejected(value)

    def test_lifecycle_cannot_make_preparation_free(self):
        value = row(self.p, workload="cache_pinned3585")
        value["result"]["lifecycle"]["wall_ns"] = 5_000_000_000
        self.rejected(value)

    def test_outer_cpu_cannot_omit_children(self):
        value = row(self.p)
        value["cell_lifecycle"]["children_cpu_after"] = copy.deepcopy(value["cell_lifecycle"]["children_cpu_before"])
        self.rejected(value)

    def test_outer_wall_cannot_omit_driver(self):
        value = row(self.p)
        value["cell_lifecycle"]["wall_ns"] = 1
        self.rejected(value)

    def test_completed_cell_cannot_exceed_deadline(self):
        value = row(self.p)
        value["cell_lifecycle"]["wall_ns"] = 180_000_000_001
        self.rejected(value)

    def test_durable_reopen_raw_value_checked(self):
        value = row(self.p, path="tcp", mode="sync", workload="cache_mixed")
        value["reopen"]["reply_hex"] = b"$1\r\n0\r\n".hex()
        self.rejected(value)

    def test_forced_server_cleanup_is_not_normal_shutdown(self):
        value = row(self.p, path="tcp")
        value["server"]["forced_kill"] = True
        self.rejected(value)

    def test_partial_rows_are_not_accepted(self):
        value = row(self.p)
        value["status"] = "partial"
        self.rejected(value)


class PanelControls(unittest.TestCase):
    def setUp(self):
        self.p = load_protocol(PROTOCOL)

    def meta(self):
        return {"schema": "pr158.lua-cache-panel.v1", "comparison": "AA", "protocol": self.p,
                "identities": {"parent": identity(self.p), "peer": identity(self.p)}, "started_ns": 1}

    def test_actual_features_and_common_oracle_gate(self):
        identities(self.meta(), self.p)
        value = self.meta()
        value["identities"]["peer"]["full_feature_verification"]["nazo-state"]["features"] = ["persistence"]
        with self.assertRaises(ValueError):
            identities(value, self.p)

    def test_missing_common_public_oracle_blocks_execution(self):
        value = self.meta()
        value["identities"]["parent"]["cache_oracles"]["executed"].pop()
        with self.assertRaises(ValueError):
            identities(value, self.p)

    def test_retention_locator_is_not_an_altered_runtime(self):
        value = self.meta()
        for library in value["identities"]["parent"]["runtime_libraries"].values():
            library["retained_path"] = "retained-target/" + library["path"]
        identities(value, self.p)
        first = next(iter(value["identities"]["parent"]["runtime_libraries"].values()))
        first["sha256"] = "0" * 64
        with self.assertRaises(ValueError):
            identities(value, self.p)

    def test_aa_uses_same_elf(self):
        value = self.meta()
        value["identities"]["peer"]["executables"]["driver"]["sha256"] = "8" * 64
        with self.assertRaises(ValueError):
            identities(value, self.p)

    def test_child_driver_source_cannot_differ(self):
        value = self.meta()
        value["identities"]["peer"]["common_driver_sources"]["lua_path_bench/cache.rs"] = "9" * 64
        with self.assertRaises(ValueError):
            identities(value, self.p)

    def test_adverse_pair_is_retained_without_trimming(self):
        case = cases(self.p)[0]
        rows, values = [], []
        for block in range(6):
            for role in ("parent", "peer"):
                rows.append({**case, "block": block, "role": role})
                metrics = {key: 1.0 for key in self.p["aa_bounds_peer_over_parent"]}
                if role == "peer" and block == 0:
                    metrics["cpu_ns_per_public_command"] = 10.0
                values.append({"metrics": metrics})
        result = paired(rows, values, self.p, "AA", [case])[0]
        self.assertTrue(result["aa_passed"])
        self.assertEqual(result["pairs"][0]["ratios"]["cpu_ns_per_public_command"], 10.0)
        self.assertFalse(paired(rows[:-1], values[:-1], self.p, "AA", [case])[0]["aa_passed"])
        self.assertFalse(paired(rows + [rows[0]], values + [values[0]], self.p, "AA", [case])[0]["aa_passed"])

    def test_incomplete_panel_retains_observation_but_blocks_ab(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder)
            schedule = plan(self.p)
            first = schedule[0]
            value = row(self.p, **{key: first[key] for key in ("path", "mode", "workload")})
            value.update(first)
            (folder / "metadata.json").write_text(json.dumps(self.meta()))
            (folder / "plan.json").write_text(json.dumps(schedule))
            (folder / "runs.jsonl").write_text(json.dumps(value) + "\n")
            original = Path.read_text

            def reject_whole_raw_read(path, *args, **kwargs):
                if path.name == "runs.jsonl":
                    raise AssertionError("raw observations must be streamed")
                return original(path, *args, **kwargs)

            with patch.object(Path, "read_text", reject_whole_raw_read):
                result = audit(folder, self.p)
            self.assertFalse(result["valid"])
            self.assertFalse(result["aa_gate"]["ab_allowed"])
            self.assertEqual(result["observed_rows"], 1)
            self.assertTrue(result["observations"][0]["valid"])
            self.assertEqual(len(result["cases"]), 32)


if __name__ == "__main__":
    unittest.main()
