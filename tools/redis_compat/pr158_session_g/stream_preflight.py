#!/usr/bin/env python3
"""Bounded read-only Git and pure-Python checks; never build or run a product.

--allow-preparation permits a disabled/pending contract and reports that state.
Without it, successful exact-commit correctness evidence and enablement are
mandatory. Neither mode executes measurements, even if execution is enabled.
"""
import argparse
import ast
import contextlib
import copy
import hashlib
import importlib.util
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
from unittest.mock import patch

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
SPEC = importlib.util.spec_from_file_location("pr158_g_stream_cloud", HERE / "stream_cloud.py")
stream = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(stream)
RUN_SPEC = importlib.util.spec_from_file_location("pr158_g_stream_runner", HERE / "run.py")
runner = importlib.util.module_from_spec(RUN_SPEC)
RUN_SPEC.loader.exec_module(runner)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--allow-preparation", action="store_true")
    args = parser.parse_args(argv)
    args.output = args.output.resolve()
    stream.require(not args.output.is_relative_to(REPO), "Keep preflight output outside source")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    stream.require(not args.output.exists(), "Do not overwrite a prior preflight receipt")
    report = {"schema": "pr158.session-g.hll-stream.preflight.v1", "not_performance": True,
              "product_executed": False, "passed": False, "checks": [], "started": stream.shared.now()}

    def check(name, ok, detail=None):
        report["checks"].append({"name": name, "passed": bool(ok), "detail": detail})
        stream.require(ok, name)

    def git(*argv):
        return subprocess.check_output(["git", "-C", str(REPO), *argv]).decode().strip()

    def rejects(function, *arguments):
        try:
            function(*arguments)
        except (RuntimeError, AssertionError):
            return True
        return False

    try:
        contract = stream.read_contract()
        report["contract_sha256"] = stream.sha(stream.CONTRACT_PATH)
        report["candidate"] = contract["candidate"]
        report["execution_enabled"] = contract["execution_enabled"]
        report["candidate_correctness_evidence"] = contract["candidate_correctness_evidence"]
        check("unchanged_cf95_harness_hashes", True, contract["inherited_files"])
        original_study_manifest = json.loads(git("show", contract["prepared_from_study_commit"] + ":" + stream.shared.SOURCE_MANIFEST))
        current_study_manifest = json.loads((REPO / stream.shared.SOURCE_MANIFEST).read_text())
        new_files = ["tools/redis_compat/pr158_session_g/" + name for name in (
            "stream_cloud.py", "stream_preflight.py", "stream-contract.json", "stream-contract.md")]
        new_files.append(".github/workflows/session-g-hll-stream-study.yml")
        check("complete_inherited_manifest_rows_preserved",
              all(current_study_manifest["files"].get(path) == entry
                  for path, entry in original_study_manifest["files"].items())
              and set(current_study_manifest["files"]) == set(original_study_manifest["files"]) | set(new_files)
              and {k: v for k, v in current_study_manifest.items() if k != "files"}
                  == {k: v for k, v in original_study_manifest.items() if k != "files"},
              {"inherited_entries": len(original_study_manifest["files"]), "new_entries": len(new_files),
               "qualification": "Incremental manifest check; not a claim to have materialized/hashed the full sparse checkout."})
        for path in new_files:
            raw = (REPO / path).read_bytes()
            stream.require(current_study_manifest["files"][path] == {
                "sha256": hashlib.sha256(raw).hexdigest(), "bytes": len(raw)}, "New study manifest differs: " + path)
        check("all_new_study_manifest_entries_match", True, new_files)
        for name in ("stream_cloud.py", "stream_preflight.py"):
            ast.parse((HERE / name).read_text(), filename=name)
        check("python_static_parse", True)
        declared = stream.declaration(contract)
        check("33_distinct_cells", len(declared["cells_in_order"]) == len({tuple(c) for c in declared["cells_in_order"]}) == 33)
        check("six_balanced_pairs", declared["pairs"] == 6 and sum(order[0] == "control"
              for order in declared["schedule_per_cell"]) == 3)
        check("inherited_nominal_intervals", declared["nominal_timed_seconds_if_all_aa_pass"] == 1584
              and declared["maximum_measurement_invocations"] == 792)
        for workload in ("kv-set", "hll-refresh"):
            setup, batch = runner.bounds(workload, 1024, "source-v1")
            check("source_v1_" + workload, (setup, batch) == (1048576, 256)
                  and (512 * 1024 * 1024 - setup - 4 * batch) // batch == 2093052)
        check("source_v1_proof_hash", stream.sha(HERE / "wal-bound-proof.md") ==
              contract["inherited_files"]["wal-bound-proof.md"]["sha256"])

        pending = copy.deepcopy(contract)
        pending["candidate"] = {"commit": None, "tree": None}
        pending["execution_enabled"] = True
        check("unbound_execute_rejected", rejects(stream.execution_guard, pending))
        pending = copy.deepcopy(contract)
        pending["execution_enabled"] = False
        check("disabled_execute_rejected", rejects(stream.execution_guard, pending))
        pending = copy.deepcopy(contract)
        pending["execution_enabled"], pending["candidate_correctness_evidence"] = True, None
        check("pending_correctness_rejected", rejects(stream.execution_guard, pending))

        check("all_overlay_methods_replaced", all(getattr(stream.Study, name) is not getattr(stream.shared.Study, name)
              for name in ("prepare", "select_source", "build", "execute")))
        object_under_test = object.__new__(stream.Study)
        original = SimpleNamespace(phase=stream.PHASE)
        object_under_test.a = original

        def fake_cell(self, *args, **kwargs):
            stream.require(self.a.phase == stream.shared.RESTORED_PHASE, "Wrong inherited schedule")
            return None

        with patch.object(stream.shared.Study, "cell", fake_cell):
            object_under_test.cell("mock-smoke")
        check("phase_adapter_success_restores_new_identity", object_under_test.a is original)

        def failed_cell(self, *args, **kwargs):
            stream.require(self.a.phase == stream.shared.RESTORED_PHASE, "Wrong inherited schedule")
            raise RuntimeError("synthetic cell failure")

        with patch.object(stream.shared.Study, "cell", failed_cell):
            rejected = rejects(object_under_test.cell, "mock-failure")
        check("phase_adapter_exception_restores_new_identity", rejected and object_under_test.a is original)

        metrics = (*stream.shared.METRICS, "primary_commands_per_second")
        rows = [{"block": block, "role": role, "surface": "native", "mode": "memory", "workload": "kv-get",
                 "minimum_samples_met": True, "time_target_met": True, "p99_reportable": True,
                 **{metric: 100.0 for metric in metrics}}
                for block in range(6) for role in ("control", "candidate")]
        known = stream.independent_ratios(rows, runner.summarize(rows, ["control", "candidate"])[0])
        check("independent_raw_six_pair_gate", known["valid"] and not known["failed_aa_metrics"])
        noisy = copy.deepcopy(rows)
        for row in noisy:
            if row["role"] == "candidate":
                row["cpu_ns_per_command"] = 106.0
        computed = stream.independent_ratios(noisy, runner.summarize(noisy, ["control", "candidate"])[0])
        check("negative_cpu_pair_medians_retained", computed["valid"] and computed["failed_aa_metrics"] == ["cpu_ns_per_command"])
        unknown = copy.deepcopy(rows)
        unknown[0]["cpu_ns_per_command"] = 0
        computed = stream.independent_ratios(unknown, runner.summarize(unknown, ["control", "candidate"])[0])
        check("zero_cpu_unknown_not_deleted", not computed["valid"] and computed["medians"]["cpu_ns_per_command"] is None
              and len(computed["ratios"]["cpu_ns_per_command"]) == 6)

        # Exercise the real CLI plan-only path, with every possible subprocess
        # and study-construction entry replaced by an immediate failure.
        with tempfile.TemporaryDirectory(prefix="hll-stream-preflight-") as temporary:
            plan = Path(temporary) / "plan-only"
            with patch.object(stream, "Study", side_effect=AssertionError("Study construction forbidden")), \
                 patch.object(subprocess, "Popen", side_effect=AssertionError("Subprocess forbidden")), \
                 contextlib.redirect_stdout(io.StringIO()):
                exit_code = stream.main(["--repo", str(REPO), "--output", str(plan)])
            result = json.loads((plan / "result.json").read_text())
            check("real_cli_plan_only_is_inert", exit_code == 0 and result["status"] == "planned_only"
                  and result["executed"] is False and not result["complete"])

        if stream.candidate_bound(contract):
            base, candidate = contract["baseline"], contract["candidate"]
            check("exact_baseline_tree", git("rev-parse", base["commit"] + "^{tree}") == base["tree"])
            check("exact_candidate_tree", git("rev-parse", candidate["commit"] + "^{tree}") == candidate["tree"])
            check("new_candidate_direct_parent", git("show", "-s", "--format=%P", candidate["commit"]) == base["commit"])
            publication = contract["publication_identity"]
            local_commit = publication["local_prepublication_commit"]
            check("published_mapping_agrees_with_actual_source",
                  publication["published_commit"] == candidate["commit"]
                  and publication["tree"] == candidate["tree"]
                  and publication["parent"] == base["commit"], publication)
            local_available = subprocess.run(["git", "-C", str(REPO), "cat-file", "-e", local_commit + "^{commit}"],
                                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0
            if local_available:
                check("local_mapping_rechecked_from_native_git",
                      git("rev-parse", local_commit + "^{tree}") == candidate["tree"]
                      and git("show", "-s", "--format=%P", local_commit) == base["commit"])
            else:
                report["local_publication_mapping"] = {
                    "status": "local_unpublished_object_not_available_not_rechecked",
                    "detail": "The local preparation receipt checked both immutable objects. "
                        "Only the published commit is built and its exact tree and parent were verified above. "
                        "No local-only object is reconstructed or required on the hosted runner."}
            paths = git("diff", "--name-only", base["commit"], candidate["commit"]).splitlines()
            check("exact_seven_changed_paths", sorted(paths) == sorted(contract["candidate_changed_paths"]) and len(paths) == 7,
                  paths)
            protected = {}
            for path in contract["wal_unchanged_paths"]:
                original = git("rev-parse", base["commit"] + ":" + path)
                actual = git("rev-parse", candidate["commit"] + ":" + path)
                protected[path] = actual
                stream.require(actual == original, "WAL dependency changed: " + path)
            check("source_v1_dependencies_exact_blobs_or_trees", True, protected)
            original_manifest = json.loads(git("show", candidate["commit"] + ":" + stream.shared.SOURCE_MANIFEST))
            changed_entries = {}
            for path in paths:
                if path == stream.shared.SOURCE_MANIFEST:
                    continue
                raw = subprocess.check_output(["git", "-C", str(REPO), "show", candidate["commit"] + ":" + path])
                entry = {"sha256": hashlib.sha256(raw).hexdigest(), "bytes": len(raw)}
                stream.require(original_manifest["files"][path] == entry, "Candidate source manifest differs: " + path)
                changed_entries[path] = entry
            check("original_candidate_changed_manifest_entries", True, changed_entries)
        else:
            report["pending"] = "Candidate SHA/tree not bound; only preparation checks were possible"
        if not args.allow_preparation:
            stream.execution_guard(contract)
        report["passed"] = True
        report["status"] = "static_preparation_passed_not_execution" if args.allow_preparation else "preflight_passed_not_execution"
    except BaseException as error:
        report["error"] = {"type": type(error).__name__, "message": str(error)}
        report["status"] = "preflight_failed_preserved"
    finally:
        report["finished"] = stream.shared.now()
        stream.save(args.output, report)
    print(json.dumps({"passed": report["passed"], "checks": len(report["checks"]), "status": report["status"],
                      "product_executed": False, "output": str(args.output), "error": report.get("error")}))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
