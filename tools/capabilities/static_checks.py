#!/usr/bin/env python3
"""Static harness tests only: no Cargo, rustc, server or network is invoked."""
from __future__ import annotations

import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import capability_probe as probe
import run_capability_ci as harness


PROFILE = {"opt_level": "0", "debuginfo": 0, "debug_assertions": True, "test": False}


def artifact(package, features, target="lib", executable=None, test=False):
    return {"reason": "compiler-artifact", "package_id": package,
            "features": features, "profile": {**PROFILE, "test": test},
            "target": {"name": package, "kind": [target]}, "executable": executable}


class FeatureChecks(unittest.TestCase):
    def setUp(self):
        self.docs = {
            harness.CORE: {"features": {"default": ["replication"], "replication": [], "timeseries": [],
                                      "key-watch": [], "persistence": [], "fixed-clock": ["persistence"]}},
            harness.SERVICE: {"features": {"default": ["replication", "cluster", "sentinel"],
                         "replication": ["nazo-state/replication"], "cluster": ["replication"], "sentinel": [],
                         "timeseries": ["nazo-state/timeseries"]},
                         "dependencies": {"nazo-state": {"path": "../..", "default-features": False,
                                                         "features": ["fixed-clock", "key-watch"]}}},
            harness.FIXTURE: {"features": {"default": ["core-replication"], "core-replication": ["nazo-state/replication"]},
                         "dependencies": {"nazo-state": {"path": "../../..", "default-features": False},
                                          "nazo-state-server": {"path": "server", "default-features": False}}}}

    def case(self, kind, features=(), default=False):
        return {"kind": kind, "features": list(features), "default_features": default}

    def test_core_off_has_no_default_features(self):
        self.assertEqual(harness.feature_contract(self.case("core"), self.docs), {harness.CORE: []})

    def test_cargo_selection_needs_one_exact_successful_test_product(self):
        repo = harness.HERE.parents[1]
        row = artifact("core", [], "test", "/out/test", test=True)
        row.update(manifest_path=str(repo / harness.MANIFESTS[harness.CORE]),
                   target={"name": "write_contract", "kind": ["test"]})
        other = dict(row, package_id="other", manifest_path="/other/Cargo.toml", executable="/out/other")
        done = {"reason": "build-finished", "success": True}

        def select(*rows):
            return harness.core_test_executable(repo, "write_contract", "\n".join(map(json.dumps, rows)))

        self.assertEqual(select(other, row, done), Path("/out/test"))
        for invalid in ((row,), (other, done), (row, dict(done, success=False)),
                        (row, dict(row, executable="/out/second"), done),
                        (dict(row, profile={"test": False}), done),
                        (dict(row, target={"name": "write_contract", "kind": ["bin"]}), done),
                        (dict(row, target={"name": "different", "kind": ["test"]}), done)):
            with self.assertRaises(harness.ContractError):
                select(*invalid)

    def test_cluster_alone_implies_service_and_core_replication(self):
        expected = harness.feature_contract(self.case("service", ["cluster"]), self.docs)
        self.assertEqual(expected[harness.SERVICE], ["cluster", "replication"])
        self.assertIn("replication", expected[harness.CORE])

    def test_sentinel_and_timeseries_do_not_enable_replication(self):
        for feature in ("sentinel", "timeseries"):
            expected = harness.feature_contract(self.case("service", [feature]), self.docs)
            self.assertNotIn("replication", expected[harness.CORE])
            self.assertNotIn("replication", expected[harness.SERVICE])

    def test_direct_core_feature_does_not_select_service_feature(self):
        expected = harness.feature_contract(self.case("service", ["nazo-state/timeseries"]), self.docs)
        self.assertEqual(expected[harness.SERVICE], [])
        self.assertIn("timeseries", expected[harness.CORE])

    def test_inherited_gates_are_standalone_correctness_steps(self):
        command = "cargo test --workspace --all-features --locked"
        job = "jobs:\n  correctness:\n    steps:\n      - "
        for step in ("run: " + command, "name: Tests\n        run: |\n          " + command):
            harness.check_inherited_gates(job + step, [command])
        for step in ("name: " + command, "run: echo " + command,
                     "if: false\n        run: " + command, "run: " + command + "\n        continue-on-error: true",
                     "run: true\n  another:\n    steps:\n      - run: " + command):
            with self.assertRaises(harness.ContractError):
                harness.check_inherited_gates(job + step, [command])

    def test_missing_matrix_value_cannot_turn_a_service_job_into_a_pin_lookup(self):
        for case in ("", "without-unknown"):
            result = subprocess.run([sys.executable, "-B", harness.HERE.parent / "ci.py",
                                     "--test-service", case], capture_output=True, text=True)
            self.assertEqual(result.returncode, 2)
            self.assertIn("unknown service case", result.stderr)
            self.assertEqual(result.stdout, "")

    def test_full_service_matrix_names_and_exclusions(self):
        cases = harness.service_cases(harness.manifests(harness.HERE.parents[1])[harness.SERVICE])
        features = harness.CAPABILITIES | {"json", "search", "disk"}
        self.assertEqual(set(cases), {"default", "minimal", "without-json-and-search", "core-search-union"}
                         | {"without-" + f for f in features})
        self.assertEqual(cases["minimal"], set())
        self.assertEqual(cases["default"], set())
        for feature in features:
            excluded = {feature, "cluster"} if feature == "replication" else {feature}
            self.assertEqual(cases["without-" + feature], features - excluded)
        self.assertEqual(cases["without-json-and-search"], harness.CAPABILITIES | {"disk"})
        self.assertEqual(cases["core-search-union"], harness.CAPABILITIES | {"disk", "nazo-state/search"})

    def test_service_log_checks_original_libraries_and_lua_absence(self):
        repo = harness.HERE.parents[1]
        rows = []
        core = ["disk", "fixed-clock", "key-watch", "persistence", "json", "search",
                "probabilistic", "replication", "timeseries", "vector"]
        for name, features in ((harness.CORE, core), (harness.SERVICE, sorted(harness.CAPABILITIES | {"disk"}))):
            row = artifact(name, features)
            row["target"]["name"] = name.replace("-", "_")
            row["manifest_path"] = str(repo / harness.MANIFESTS[name])
            row["profile"]["debuginfo"] = 2
            rows.append(row)
        rows.append({"reason": "build-finished", "success": True})
        with tempfile.TemporaryDirectory() as work:
            directory = Path(work)

            def gate(items, case="core-search-union"):
                (directory / "service.log").write_text("Compiling...\n" + "\n".join(map(json.dumps, items)))
                with patch("builtins.print"):
                    harness.verify_service_log(repo, directory, case)

            gate(rows)
            result = json.loads((directory / "features.json").read_text())
            self.assertEqual(result["expected"], result["observed"])
            # Both rows run the same service tests. Only the core artifact differs.
            with self.assertRaises(harness.ContractError):
                gate(rows, "without-json-and-search")
            with self.assertRaises(harness.ContractError):
                gate(rows, "unknown")
            for invalid in (rows[1:], rows + [artifact("omnilua", [])],
                            rows + [{**rows[1], "features": ["search"]}]):
                with self.assertRaises(harness.ContractError):
                    gate(invalid)

    def test_union_preserves_service_empty(self):
        expected = harness.feature_contract(self.case("union", default=True), self.docs)
        self.assertEqual(expected[harness.SERVICE], [])
        self.assertIn("replication", expected[harness.CORE])

    def test_negative_union_really_removes_core_replication(self):
        expected = harness.feature_contract(self.case("compile-fail"), self.docs)
        self.assertNotIn("replication", expected[harness.CORE])
        self.assertEqual(expected[harness.SERVICE], [])

    def test_accidental_service_default_enable_is_rejected(self):
        self.docs[harness.FIXTURE]["dependencies"][harness.SERVICE]["default-features"] = True
        with self.assertRaises(harness.ContractError):
            harness.feature_contract(self.case("union", default=True), self.docs)

    def test_actual_artifact_extra_feature_is_rejected(self):
        rows = [artifact("core", ["replication"]), {"reason": "build-finished", "success": True}]
        with self.assertRaises(harness.ContractError):
            harness.artifact_feature_gate(rows, {"core": harness.CORE}, {harness.CORE: []})

    def test_metadata_without_compiler_artifacts_is_not_coverage(self):
        with self.assertRaises(harness.ContractError):
            harness.artifact_feature_gate([{"reason": "build-finished", "success": True}], {}, {harness.CORE: []})

    def test_actual_union_feature_receipt_is_accepted(self):
        rows = [artifact("core", ["replication"]), artifact("server", []), {"reason": "build-finished", "success": True}]
        self.assertEqual(set(harness.artifact_feature_gate(rows, {"core": harness.CORE, "server": harness.SERVICE},
                         {harness.CORE: ["replication"], harness.SERVICE: []})), {harness.CORE, harness.SERVICE})

    def test_wrong_profile_cannot_masquerade_as_correctness_profile(self):
        row = artifact("core", [])
        row["profile"]["debug_assertions"] = False
        with self.assertRaises(harness.ContractError):
            harness.artifact_feature_gate([row, {"reason": "build-finished"}], {"core": harness.CORE}, {harness.CORE: []})


class OracleChecks(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="static-check-", dir=harness.HERE)
        self.repo = Path(self.temporary.name)
        relative = "crates/nazo-state/tests/fixtures/replication_feature_union/src/lib.rs"
        source = self.repo / relative
        source.parent.mkdir(parents=True)
        source.write_text("use X;\nfn witness() {\n    store.native_set_replica_mode(true);\n}\n")
        self.case = {"manifest": "crates/nazo-state/tests/fixtures/replication_feature_union/Cargo.toml", "expected_error": {
            "code": "E0599", "method": "native_set_replica_mode", "source": relative,
            "witness": "store.native_set_replica_mode(true);"}}
        self.message = {"reason": "compiler-message", "package_id": "fixture", "message": {
            "level": "error", "code": {"code": "E0599"}, "message": "no method named native_set_replica_mode",
            "spans": [{"file_name": "src/lib.rs", "is_primary": True, "line_start": 3, "line_end": 3}]}}
        self.finish = {"reason": "build-finished", "success": False}

    def tearDown(self):
        self.temporary.cleanup()

    def gate(self, messages=None, rc=101):
        return harness.negative_gate(messages or [self.message, self.finish], rc, self.case, "fixture", self.repo)

    def test_exact_e0599_is_accepted(self):
        self.assertEqual(self.gate()["warning_count"], 0)

    def test_unused_import_warning_does_not_mask_expected_e0599(self):
        warning = {"reason": "compiler-message", "package_id": "fixture", "message": {"level": "warning", "message": "unused import"}}
        self.assertEqual(self.gate([warning, self.message, self.finish])["warning_count"], 1)

    def test_dependency_compile_error_is_not_success(self):
        error = copy.deepcopy(self.message)
        error["package_id"] = "dependency"
        with self.assertRaises(harness.ContractError):
            self.gate([error, self.finish])

    def test_additional_error_is_not_success(self):
        with self.assertRaises(harness.ContractError):
            self.gate([self.message, copy.deepcopy(self.message), self.finish])

    def test_wrong_error_or_method_is_not_success(self):
        for field, value in (("code", {"code": "E0432"}), ("message", "no method named native_other")):
            error = copy.deepcopy(self.message)
            error["message"][field] = value
            with self.assertRaises(harness.ContractError):
                self.gate([error, self.finish])

    def test_wrong_span_is_not_success(self):
        for field, value in (("file_name", "some-other/src/lib.rs"), ("line_start", 4)):
            error = copy.deepcopy(self.message)
            error["message"]["spans"][0][field] = value
            with self.assertRaises(harness.ContractError):
                self.gate([error, self.finish])

    def test_wrong_exit_or_missing_finish_is_not_success(self):
        with self.assertRaises(harness.ContractError):
            self.gate(rc=1)
        with self.assertRaises(harness.ContractError):
            self.gate([self.message])

    def test_zero_or_ignored_exact_match_is_rejected(self):
        for text in ("test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 0.00s",
                     "test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 7 filtered out; finished in 0.00s"):
            with self.assertRaises(harness.ContractError):
                harness.assert_one_test_passed(text)

    def test_last_real_test_summary_controls_result(self):
        passed = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 0.00s"
        harness.assert_one_test_passed(passed)
        with self.assertRaises(harness.ContractError):
            harness.assert_one_test_passed(passed + "\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 0.00s")

    def test_test_list_uses_full_exact_names_only(self):
        self.assertEqual(harness.parse_test_list("m::a: test\nm::b: benchmark\n2 tests, 0 benchmarks\n"), {"m::a"})


class PlanningChecks(unittest.TestCase):
    def test_default_cli_is_plan_only(self):
        arguments = harness.parser().parse_args(["--repo", "/unread", "--output", "/unwritten"])
        self.assertFalse(arguments.execute)

    def test_build_cli_is_locked_offline_and_feature_explicit(self):
        args = harness.parser().parse_args(["--repo", "/repo", "--output", "/out"])
        case = {"manifest": "Cargo.toml", "package": harness.SERVICE, "default_features": False, "features": ["cluster"]}
        channel = harness.rust_channel(harness.HERE.parents[1])
        command = harness.cargo_command({"toolchain": channel}, "test", args, case)
        self.assertEqual(command[:3], ["cargo", "+" + channel, "test"])
        self.assertIn("--locked", command)
        self.assertIn("--offline", command)
        self.assertIn("--no-default-features", command)
        self.assertEqual(command[command.index("--features") + 1], "cluster")
        self.assertNotIn("--all-features", command)

    def test_no_shell_interpolation_in_commands(self):
        source = (harness.HERE / "run_capability_ci.py").read_text()
        self.assertNotIn("shell=True", source)
        self.assertIn("start_new_session=True", source)

    def test_only_exact_rust_releases_are_valid(self):
        with tempfile.TemporaryDirectory() as work:
            repo = Path(work)
            for value in ("stable", "1.101", "1.101.0-beta"):
                (repo / "rust-toolchain.toml").write_text(f'[toolchain]\nchannel = "{value}"\n')
                with self.assertRaises(harness.ContractError):
                    harness.rust_channel(repo)

    def test_case_selection_preserves_order_and_prerequisites(self):
        repo = harness.HERE.parents[1]
        matrix = harness.HERE / "matrix.json"
        positive, negative = "feature-union-positive", "core-api-absent"
        chosen = harness.select_matrix(repo, matrix, [negative, positive])
        self.assertEqual([case["id"] for case in chosen["cases"]], [positive, negative])
        for invalid in ([negative], ["unknown"], [positive, positive]):
            with self.assertRaises(harness.ContractError):
                harness.select_matrix(repo, matrix, invalid)

    def test_selected_core_union_is_the_shared_fixture(self):
        matrix = json.loads((harness.HERE / "matrix.json").read_text())
        cells = {cell["id"]: cell for cell in matrix["cases"]}
        self.assertEqual(cells["feature-union-positive"]["manifest"], cells["core-api-absent"]["manifest"])
        self.assertEqual(cells["core-api-absent"]["requires"], "feature-union-positive")
        self.assertIn("timeseries-explicit", cells["server-timeseries-only"]["probes"])
        self.assertEqual(cells["server-timeseries-only"]["features"], ["timeseries"])

    def test_probe_key_selection_is_in_declared_ranges(self):
        a, slot_a = probe.choose_key(0, 8191, "a")
        b, slot_b = probe.choose_key(8192, 16383, "b")
        self.assertNotEqual(a, b)
        self.assertTrue(0 <= slot_a < 8192 <= slot_b < 16384)

    def test_new_probe_rejects_wrong_samples(self):
        frame = ["*", [["*", [["$", "6b"], ["*", []], ["*", [[":", "1"], ["$", "3131"]]]]]]]
        with self.assertRaises(harness.ContractError):
            probe.samples(frame, False)

    def test_import_has_no_process_or_socket_action(self):
        # Fresh module execution is guarded: no accidental top-level launch.
        import importlib.util
        with patch.object(harness.subprocess, "Popen", side_effect=AssertionError("unexpected process")), \
             patch.object(probe.socket, "socket", side_effect=AssertionError("unexpected socket")):
            spec = importlib.util.spec_from_file_location("capability_probe_static", harness.HERE / "capability_probe.py")
            spec.loader.exec_module(importlib.util.module_from_spec(spec))


if __name__ == "__main__":
    unittest.main(verbosity=2)
