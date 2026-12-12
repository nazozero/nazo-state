"""Small synthetic gate/retention controls; no Rust or database execution."""
from __future__ import annotations

import copy
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import preserve
import run_gate as gate


class GateControls(unittest.TestCase):
    def test_outer_stdout_requires_every_selected_name_and_one_summary(self):
        names = ["replication::first", "replication::second"]
        text = ("running 2 tests\ntest replication::first ... ok\n"
                "test replication::second ... emitted metric\nok\n"
                "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 0.01s\n")
        self.assertEqual(gate.passing_outer_stdout(text, names, 5)["tests"], names)
        for changed in (text.replace("second", "first"), text.replace("second", "unexpected"),
                        text.replace("emitted metric\nok", "FAILED"), text + text.splitlines()[-1] + "\n",
                        text.replace("running 2", "running 1"), text.replace("3 filtered", "4 filtered")):
            with self.subTest(changed=changed), self.assertRaises(gate.GateError):
                gate.passing_outer_stdout(changed, names, 5)

    def test_nested_stderr_must_be_a_successful_selected_bounded_child(self):
        name = "replication::failover::lock_tests::direct_abort_completes_while_handoff_waits_for_history"
        text = ("FAILOVER_LOCK_ORACLE child_timed_out=false scheduled=true status=exit status: 0\n"
                f"running 1 test\ntest {name} ... "
                "FAILOVER_LOCK_ORACLE schedule=ready history_owned=true active_available=true exec=false\n"
                "FAILOVER_LOCK_ORACLE completed exec=false\nok\n"
                "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 4 filtered out; finished in 0.01s\n")
        self.assertEqual(gate.nested_stderr_receipts(text, [name], 5)[0]["name"], name)
        for changed in (text.replace("child_timed_out=false", "child_timed_out=true"),
                        text.replace("status: 0", "status: 1"), text.replace("completed exec=false", "omitted"),
                        text.replace(name, "replication::unexpected"), text + text,
                        text.split("\n", 1)[1]):
            with self.subTest(changed=changed), self.assertRaises(gate.GateError):
                gate.nested_stderr_receipts(changed, [name], 5)

    def plan(self):
        return {"parent": "a" * 40, "candidate": "b" * 40,
                "oracle_files": ["crates/example/oracle.rs"], "production_delta": ["crates/example/runtime.rs"],
                "minimum_replication_tests": {"all": 1, "replication": 1}, "minimum_cluster_tests": 1,
                "resource_policy": copy.deepcopy(gate.RESOURCE_POLICY),
                "cases": [{"name": "replication::follower::tests::binding::common", "receipt_marker": gate.RESOURCE_MARKER}]}

    def test_common_pass_plan_rejects_counterexample_and_source_overlap(self):
        plan = self.plan()
        self.assertEqual(gate.validate_plan(plan), plan)
        for selection in ("all", "replication"):
            self.assertEqual(len(gate.selected_cases(plan, selection)), 1)
        for mutation in ("counterexample", "overlap", "traversal", "weakened_policy"):
            invalid = copy.deepcopy(plan)
            if mutation == "counterexample":
                invalid["cases"][0]["parent"] = "counterexample"
            elif mutation == "overlap":
                invalid["production_delta"] = invalid["oracle_files"]
            elif mutation == "traversal":
                invalid["oracle_files"] = ["../outside.rs"]
            else:
                invalid["resource_policy"]["cold_allocation_reduction"] = 1
            with self.subTest(mutation=mutation), self.assertRaises(gate.GateError):
                gate.validate_plan(invalid)

    def artifact(self, source, fresh=False, core=False):
        return {"reason": "compiler-artifact", "fresh": fresh, "features": ["replication"],
                "target": {"name": "nazo_state" if core else "nazo_state_server", "kind": ["lib"],
                           "src_path": str(source / ("src/lib.rs" if core else "crates/nazo-state-server/src/lib.rs"))},
                "profile": {"test": not core}, "executable": None if core else str(source / "server-test")}

    def test_cargo_classifies_only_explicit_script_lines(self):
        with tempfile.TemporaryDirectory() as temporary:
            source, path = Path(temporary) / "source", Path(temporary) / "cargo.log"
            script = "[proc-macro2 1.0.107] cargo:rustc-check-cfg=cfg(fuzzing)"
            valid = json.dumps(self.artifact(source)) + "\n" + json.dumps({"reason": "build-finished", "success": True}) + "\n"
            path.write_text(script + "\n" + valid)
            verbose = []
            artifact, workspace = gate.cargo_artifact(path, source, verbose)
            self.assertFalse(artifact["fresh"])
            self.assertEqual(len(workspace), 1)
            self.assertEqual(verbose[0]["line"], 1)
            self.assertEqual(verbose[0]["text"], script)
            for invalid in ("unknown stdout\n", '{"reason":\n', "[]\n"):
                path.write_text(invalid + valid)
                with self.subTest(invalid=invalid), self.assertRaises(gate.GateError):
                    gate.cargo_artifact(path, source, [])

    def test_cargo_rejects_reused_workspace_error_and_duplicate_finish(self):
        with tempfile.TemporaryDirectory() as temporary:
            source, path = Path(temporary) / "source", Path(temporary) / "cargo.log"
            finish = {"reason": "build-finished", "success": True}
            variants = [[self.artifact(source, fresh=True), finish],
                        [self.artifact(source), self.artifact(source, fresh=True, core=True), finish],
                        [self.artifact(source), finish, finish],
                        [self.artifact(source), {"reason": "compiler-message", "message": {"level": "error"}}, finish]]
            for rows in variants:
                path.write_text("".join(json.dumps(row) + "\n" for row in rows))
                with self.subTest(rows=rows), self.assertRaises(gate.GateError):
                    gate.cargo_artifact(path, source, [])

    def test_list_requires_exact_nonzero_name_count(self):
        self.assertEqual(gate.parse_test_list("replication::one: test\ncluster::two: test\n\n2 tests, 0 benchmarks\n"),
                         ["replication::one", "cluster::two"])
        for text in ("0 tests, 0 benchmarks\n", "replication::one: test\n2 tests, 0 benchmarks\n",
                     "replication::one: test\nreplication::one: test\n2 tests, 0 benchmarks\n",
                     "replication::one: test\n1 test, 1 benchmark\n"):
            with self.subTest(text=text), self.assertRaises(gate.GateError):
                gate.parse_test_list(text)

    def test_parent_failure_zero_hit_timeout_and_wrong_filtered_count_never_pass(self):
        cases = [(0, False, "ok", 1, 0, 0, 2, True),
                 (101, False, "FAILED", 0, 1, 0, 2, False),
                 (0, False, "ok", 0, 0, 0, 3, False),
                 (0, True, "ok", 1, 0, 0, 2, False),
                 (0, False, "ok", 0, 0, 1, 2, False),
                 (0, False, "ok", 1, 0, 0, 0, False)]
        with tempfile.TemporaryDirectory() as temporary:
            for index, (code, timed_out, status, passed, failed, ignored, filtered, expected) in enumerate(cases):
                def fake_run(command, *, cwd, directory, timeout, env):
                    directory.mkdir()
                    (directory / "stdout.log").write_text(
                        f"test result: {status}. {passed} passed; {failed} failed; {ignored} ignored; 0 measured; {filtered} filtered out; finished in 0.01s\n")
                    (directory / "stderr.log").write_text("")
                    return {"returncode": code, "timed_out": timed_out, "command": command}
                directory = Path(temporary) / str(index)
                case = {"name": self.plan()["cases"][0]["name"]}
                with self.subTest(index=index), patch.object(gate, "run", fake_run):
                    result = gate.run_case(SimpleNamespace(test_timeout=1), Path(temporary) / "never-executed", Path(temporary), {},
                                           case, "parent", directory, 3)
                    self.assertEqual(result["passed"], expected)

    def test_resource_receipt_is_one_complete_object(self):
        marker = "F_BINDING_METRICS_JSON"
        value = {"schema": "pr158-follower-binding-metrics-v1", "follower_bytes": 64}
        self.assertEqual(gate.parse_resource_receipt("test replication::metric ... " + marker + json.dumps(value) + "\nok\n", marker), value)
        for text in (marker + "[]", marker + "{", marker + "{}", marker + "{}\n" + marker + "{}"):
            with self.subTest(text=text), self.assertRaises(gate.GateError):
                gate.parse_resource_receipt(text, marker)

    def phase(self, allocations, size=8, deallocations=0):
        return {"allocations": allocations, "deallocations": deallocations, "reallocations": 0,
                "requested_bytes": allocations * size, "released_bytes": deallocations * size,
                "live_bytes": (allocations - deallocations) * size, "live_allocations": allocations - deallocations,
                "peak_live_bytes": allocations * size, "metrics_complete": True, "dropped_events": 0,
                "layouts": [{"size": size, "align": 8, "allocations": allocations, "deallocations": deallocations,
                             "reallocations_from": 0, "reallocations_to": 0}] if allocations or deallocations else []}

    def resources(self):
        lifecycle = {"backend_strong_after_initialize": 1, "waiters_strong_after_initialize": 1,
                     "backend_weak_after_initialize": 3, "waiters_weak_after_initialize": 2,
                     "backend_drops_before_follower_drop": 1, "cold_backend_drops": 1,
                     "backend_unavailable_before_follower_drop": True, "waiters_unavailable_with_follower_retained": True,
                     "follower_unavailable_after_drop": True}
        parent = {"schema": gate.RESOURCE_SCHEMA, "follower_bytes": 64, "follower_align": 8,
                  "initialize": self.phase(2), "cold_construct_drop": self.phase(5, deallocations=5), "lifecycle": lifecycle}
        candidate = copy.deepcopy(parent)
        candidate.update(initialize=self.phase(0), cold_construct_drop=self.phase(3, deallocations=3))
        return parent, candidate

    def test_mechanical_policy_rejects_valid_but_regressive_models(self):
        parent, candidate = self.resources()
        self.assertTrue(gate.compare_resources(parent, candidate, gate.RESOURCE_POLICY)["passed"])
        for label in ("larger_follower", "initialize_allocation", "one_not_two_removed", "cold_byte_shift", "probe_weak_header_retained"):
            changed = copy.deepcopy(candidate)
            if label == "larger_follower":
                changed["follower_bytes"] = 72
            elif label == "initialize_allocation":
                changed["initialize"] = self.phase(1, deallocations=1)
            elif label == "one_not_two_removed":
                changed["cold_construct_drop"] = self.phase(4, deallocations=4)
            elif label == "cold_byte_shift":
                changed["cold_construct_drop"] = self.phase(3, size=16, deallocations=3)
            else:
                changed["cold_construct_drop"] = self.phase(3, deallocations=2)
            gate.validate_resource(changed)
            with self.subTest(label=label), self.assertRaises(gate.GateError):
                gate.compare_resources(parent, changed, gate.RESOURCE_POLICY)

    def test_resource_integrity_and_lifecycle_are_not_inferred_from_counts(self):
        parent, candidate = self.resources()
        signed = copy.deepcopy(parent)
        signed["initialize"] = self.phase(1, deallocations=2)
        self.assertEqual(gate.validate_resource(signed)["initialize"]["live_bytes"], -8)
        for label in ("incomplete", "dropped_event", "nonconserving", "layout_omission", "shared_strong_retained", "weak_still_upgrades"):
            changed = copy.deepcopy(candidate)
            if label == "incomplete":
                changed["initialize"]["metrics_complete"] = False
            elif label == "dropped_event":
                changed["cold_construct_drop"]["dropped_events"] = 1
            elif label == "nonconserving":
                changed["cold_construct_drop"]["live_bytes"] = 1
            elif label == "layout_omission":
                changed["cold_construct_drop"]["layouts"] = []
            elif label == "shared_strong_retained":
                changed["lifecycle"]["backend_strong_after_initialize"] = 2
            else:
                changed["lifecycle"]["waiters_unavailable_with_follower_retained"] = False
            with self.subTest(label=label), self.assertRaises(gate.GateError):
                gate.validate_resource(changed)

    def test_manifest_feature_selection_excludes_default(self):
        with tempfile.TemporaryDirectory() as temporary:
            source = Path(temporary)
            manifest = source / "crates/nazo-state-server/Cargo.toml"
            manifest.parent.mkdir(parents=True)
            manifest.write_text('[features]\ndefault=["cluster"]\ncluster=["replication"]\nreplication=["nazo-state/replication"]\n')
            self.assertEqual(gate.expected_service_features(source, "replication"), ["replication"])
            self.assertEqual(gate.expected_service_features(source, "all"), ["cluster", "default", "replication"])

    def test_original_non_elf_bytes_survive_native_git_with_crlf(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            incoming = root / "incoming"
            name = "pr158-f-replication-binding-1-1-all-debug"
            files = {"out/meta/sources/receipt.json": b'{"source_overlay":false}\r\n',
                     "out/response.bin": b'$3\r\na\x00b\r\n',
                     "out/result.json": b'{"passed":false}\n',
                     "out/elf/all/debug/parent.elf": b'\x7fELFactual-test-fixture'}
            inventory = {}
            for relative, data in files.items():
                path = incoming / name / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(data)
                inventory[str(Path(relative).relative_to("out"))] = {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
            (incoming / name / "out/file-hashes.json").write_text(json.dumps(inventory))
            publication = root / "publication.json"
            publication.write_text(json.dumps({"artifacts": [{"name": name, "id": 123, "digest": "sha256:" + "a" * 64}],
                                               "original_matrix_result": "failure"}))
            repository = root / "repo"
            repository.mkdir()
            def git(*args):
                subprocess.run(["git", *args], cwd=repository, check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            git("init", "-q")
            git("config", "core.autocrlf", "true")
            (repository / ".gitattributes").write_text("* text=auto\n")
            preserve.retain(incoming, publication, repository / "evidence")
            git("add", ".")
            git("-c", "user.name=F control", "-c", "user.email=f-control@example.invalid", "commit", "-qm", "original evidence control")
            previous = Path.cwd()
            try:
                import os
                os.chdir(repository)
                preserve.verify(Path("evidence"))
                with self.assertRaises(RuntimeError):
                    preserve.verify(repository / "evidence")
            finally:
                os.chdir(previous)
            receipt = json.loads((repository / "evidence/retention-receipt.json").read_text())
            self.assertEqual(receipt["original_publication"]["original_matrix_result"], "failure")
            self.assertEqual(sum(not row["retained_in_git"] for row in receipt["files"].values()), 1)
            self.assertFalse((repository / "evidence/raw" / name / "out/elf/all/debug/parent.elf").exists())


if __name__ == "__main__":
    unittest.main(verbosity=2)
