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
SPEC = importlib.util.spec_from_file_location("pr158_g_stream_cloud", HERE / "cow_cloud.py")
stream = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(stream)
RUN_SPEC = importlib.util.spec_from_file_location("pr158_g_stream_runner", HERE / "run.py")
runner = importlib.util.module_from_spec(RUN_SPEC)
RUN_SPEC.loader.exec_module(runner)



def staged_gate_checks(contract, check):
    screen = contract["screen_common_cells_in_order"]
    rest = contract["conditional_continuation_cells_in_order"]
    full = contract["complete_service_cells_in_order"]
    check("8_plus_disjoint_28_equals_exact_36", len(screen) == 8 and len(rest) == 28 and len(full) == 36
          and not set(map(tuple, screen)) & set(map(tuple, rest))
          and set(map(tuple, screen + rest)) == set(map(tuple, full)))
    def row(shape, throughput=1.0):
        return {"name": "ab-" + "-".join(shape), "surface": shape[0], "mode": shape[1], "workload": shape[2],
                "valid": True, "summary": {"paired_medians": {**{m: 1.0 for m in stream.shared.METRICS},
                                                          "commands_per_second": throughput}}}
    ten = [row(shape, 1.1 if shape[2] == "topk-cow-wide-borrowed" else 1.0)
           for shape in screen + contract["mechanism_cells_in_order"]]
    check("screen_pass_only_authorizes_registered_28", stream.screen_gate(ten)["continue_to_preregistered_28"]
          and not stream.screen_gate(ten)["automatic_acceptance"])
    for metric, value in (("commands_per_second", .949), ("cpu_ns_per_command", 1.051),
                          ("p99_us", 1.151), ("rss_kib", 1.051), ("pss_kib", 1.051)):
        bad = copy.deepcopy(ten); bad[-1]["summary"]["paired_medians"][metric] = value
        result = stream.screen_gate(bad)
        check("owned_or_other_adverse_HOLD_" + metric, not result["continue_to_preregistered_28"]
              and result["valid_adverse_cells"])
    bad = copy.deepcopy(ten); bad[0].update(valid=False, summary=None, skipped=True)
    check("any_screen_unresolved_HOLD", not stream.screen_gate(bad)["continue_to_preregistered_28"])
    flat = copy.deepcopy(ten); flat[-2]["summary"]["paired_medians"]["commands_per_second"] = 1.0
    flat[-1]["summary"]["paired_medians"]["commands_per_second"] = 2.0
    check("owned_win_cannot_replace_borrowed_primary", not stream.screen_gate(flat)["continue_to_preregistered_28"])
    for mode in ("pass", "adverse", "unknown", "no_mechanism_win"):
        simulated = object.__new__(stream.Study)
        simulated.contract = contract; simulated.report = {"stages": [], "inconclusive_cells": []}
        simulated.prepare = lambda: None; simulated.checkpoint = lambda: None; simulated.smoke = lambda *a: None
        builds, common_calls, mechanism_calls = [], [], []
        def build(name, full):
            builds.append(name); return Path("/not-executed/" + name)
        def paired(label, control_name, control, candidate, workload, surface, durability):
            shape = [surface, durability, workload]; common_calls.append(shape)
            result = row(shape)
            if shape == screen[0]:
                if mode == "adverse": result["summary"]["paired_medians"]["p99_us"] = 1.2
                if mode == "unknown": result.update(valid=False, summary=None, skipped=True)
            return result
        def paired_mechanism(surface, workload):
            shape = [surface, "memory", workload]; mechanism_calls.append(shape)
            return row(shape, 1.1 if workload == "topk-cow-wide-borrowed" and mode != "no_mechanism_win" else 1.0)
        simulated.build = build; simulated.paired = paired; simulated.paired_mechanism = paired_mechanism
        simulated.execute()
        check("real_execute_control_flow_" + mode,
              builds == ["baseline", stream.NAME] and mechanism_calls == contract["mechanism_cells_in_order"]
              and common_calls == (screen + rest if mode == "pass" else screen)
              and simulated.report["full_service_complete"] == (mode == "pass")
              and simulated.report["automatic_acceptance"] is False)
    fake = object.__new__(stream.Study)
    fake.mechanisms = {"baseline": Path("/not-executed/base"), stream.NAME: Path("/not-executed/new")}
    fake.report = {"stages": []}; fake.checkpoint = lambda: None
    calls = []
    def bad_aa(*arguments):
        calls.append(arguments)
        return {"name": "synthetic-aa", "passed": False}
    fake.mechanism_cell = bad_aa
    skipped = fake.paired_mechanism("mechanism-owned", "topk-cow-direct-owned")
    check("failed_mechanism_aa_never_invokes_ab", len(calls) == 1 and skipped["skipped"] and not skipped["valid"])



def mechanism_row_checks(contract, check):
    spec = importlib.util.spec_from_file_location("cow_mechanism_preflight", HERE / "cow_mechanism.py")
    mechanism = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mechanism)
    for workload, width in (("topk-cow-wide-borrowed", 256), ("topk-cow-direct-owned", 1)):
        for phase, seconds in (("aa", 1.0), ("ab", 3.0)):
            before = {"cpu_ns": 0, "rss_kib": 1000, "pss_kib": 800, "peak_rss_kib": 1200}
            after = {**before, "cpu_ns": 100000000}
            row = {"workload": workload, "samples": 1000, "commands": 1000, "primary_commands": 1000,
                "batch_commands": 1, "completed_batches": 1004, "seconds": seconds,
                "minimum_samples_met": True, "time_target_met": True, "p99_reportable": True,
                "debug_assertions": False, "p50_us": 1000.0, "p99_us": 1000.0,
                "cpu_total_ns": 100000000, "cpu_ns_per_command": 100000.0,
                "cpu_ns_per_primary_command": 100000.0, "commands_per_second": 1000 / seconds,
                "primary_commands_per_second": 1000 / seconds, "process_sample_before": before,
                "process_sample_after": after, **{k: after[k] for k in ("rss_kib", "pss_kib", "peak_rss_kib")},
                "fixture_k": 1, "fixture_width": width, "fixture_depth": 4,
                "fixture_decay_bits": int("3feccccccccccccd", 16), "fixture_count": 100000,
                "fixture_amount": 1, "fixture_seed": int("0123456789abcdef", 16)}
            mechanism.validate_row(row, [(1000000, 1000)], phase, contract)
            check("synthetic_mechanism_raw_schema_" + workload + "_" + phase, True)
            row["fixture_seed"] += 1
            try:
                mechanism.validate_row(row, [(1000000, 1000)], phase, contract)
            except RuntimeError:
                rejected = True
            else:
                rejected = False
            check("actual_seed_mismatch_rejected_" + workload + "_" + phase, rejected)

def receipt_checks(contract, check):
    spec = importlib.util.spec_from_file_location("cow_receipt_preflight", HERE / "cow_mechanism.py")
    mechanism = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mechanism)
    with tempfile.TemporaryDirectory(prefix="topk-cow-receipts-") as temporary:
        directory = Path(temporary)
        binary = directory / "synthetic-a.elf"
        duplicate = directory / "synthetic-b.elf"
        # These are inert bytes. No product is compiled, launched or measured.
        binary.write_bytes(b"\x7fELFsynthetic-preflight-only")
        duplicate.write_bytes(binary.read_bytes())
        fake = object.__new__(stream.Study)
        fake.a = SimpleNamespace(output=directory)
        fake.report = {}
        for label, path in (("first", binary), ("duplicate", duplicate)):
            fake.freeze_elf(label, stream.receipt(path))
        index = json.loads((directory / "elf-index.json").read_text())
        entry = index[stream.sha(binary)]
        check("unique_elf_body_retains_two_consumers", len(index) == 1
              and len(list((directory / "elf-bodies").iterdir())) == 1
              and [row["label"] for row in entry["consumers"]] == ["first", "duplicate"]
              and stream.receipt(Path(entry["body"]["path"])) == entry["body"])
        source = {**contract["baseline"], "head": contract["baseline"]["commit"],
                  "untracked": [], "diff_sha256": stream.EMPTY_SHA}
        library = {"path": str(directory / "link-time-only.rlib"), "sha256": "0" * 64, "bytes": 0}
        product = {"complete": True, "source": source, "profile": contract["profile"],
                   "rustc": "synthetic record only\nrelease: 1.100.0",
                   "libraries": {"nazo_state": library}}
        product_path = directory / "product.json"
        stream.save(product_path, product)
        binding = {"schema": "pr158.session-g.topk-cow.mechanism-build.v1", "complete": True,
                   "source": source, "profile": product["profile"], "rustc": product["rustc"],
                   "core_features_exact": contract["core_features_exact"],
                   "product_manifest": stream.receipt(product_path), "native_library_at_link": library,
                   "source_files": {name: stream.receipt(HERE / name) for name in contract["supplement_files"]},
                   "binary": stream.receipt(binary)}
        binding_path = directory / "mechanism.json"
        stream.save(binding_path, binding)
        check("full_path_receipts_bind_product_and_supplement",
              mechanism.verify_build(binding_path, contract["baseline"], contract) == binding)
        product_path.write_text(product_path.read_text() + "\n")
        try:
            mechanism.verify_build(binding_path, contract["baseline"], contract)
        except RuntimeError:
            rejected = True
        else:
            rejected = False
        check("changed_original_product_receipt_rejected", rejected)


def oracle_checks(contract, check, git):
    original = subprocess.check_output(["git", "-C", str(REPO), "show",
                                       contract["baseline"]["commit"] + ":src/native/probabilistic/topk.rs"])
    prefix = original.split(b"\n#[cfg(test)]\nmod tests {", 1)[0] + b"\n"
    oracle = (HERE / "cow_parent_6f3.rs").read_bytes()
    actual = oracle[oracle.index(b"use super::*;\n"):].removesuffix(b"// Frozen production ends above.\n")
    check("supplement_parent_production_prefix_byte_identical", actual == prefix,
          {"full_source_sha256": hashlib.sha256(original).hexdigest(), "prefix_sha256": hashlib.sha256(prefix).hexdigest()})
    base = contract["baseline"]["commit"]
    prob = git("show", base + ":src/native/probabilistic.rs")
    packed = git("show", base + ":src/native/packed.rs")
    native = git("show", base + ":src/native/mod.rs")
    helpers = (HERE / "cow_oracle.rs").read_text()
    pieces = [prob[prob.index("struct Reader"):prob.index("pub fn hash64")],
              prob[prob.index("pub fn hash32"):prob.index("impl<B: NativeBackend>")],
              packed[packed.index("pub(super) fn take_array"):packed.index("pub(super) fn header")],
              packed[packed.index("pub(super) fn append"):packed.index("pub(super) fn range")],
              native[native.index("fn invalid(message:"):native.index("/// Redis DIGEST")]]
    check("frozen_format_hash_helpers_unchanged", all(piece.strip() in helpers for piece in pieces))
    check("supplement_source_hashes_bound", bool(contract["supplement_files"]))

def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--allow-preparation", action="store_true")
    args = parser.parse_args(argv)
    args.output = args.output.resolve()
    stream.require(not args.output.is_relative_to(REPO), "Keep preflight output outside source")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    stream.require(not args.output.exists(), "Do not overwrite a prior preflight receipt")
    report = {"schema": "pr158.session-g.topk-cow.preflight.v1", "not_performance": True,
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
            "cow_cloud.py", "cow_preflight.py", "cow-contract.json", "cow-contract.md",
            "cow_mechanism.py", "cow_mechanism.rs", "cow_oracle.rs", "cow_parent_6f3.rs")]
        new_files.append(".github/workflows/session-g-topk-cow-study.yml")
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
        for name in ("cow_cloud.py", "cow_preflight.py", "cow_mechanism.py"):
            ast.parse((HERE / name).read_text(), filename=name)
        check("python_static_parse", True)
        declared = stream.declaration(contract)
        screen = contract["screen_common_cells_in_order"] + contract["mechanism_cells_in_order"]
        check("10_distinct_screen_cells", len(screen) == len({tuple(c) for c in screen}) == 10)
        check("six_balanced_pairs", declared["pairs"] == 6 and sum(order[0] == "control"
              for order in declared["schedule_per_cell"]) == 3)
        check("inherited_nominal_intervals", declared["screen_nominal_timed_seconds_if_all_aa_pass"] == 480
              and declared["conditional_nominal_timed_seconds_if_all_aa_pass"] == 1344
              and declared["maximum_measurement_invocations"] == 912)
        for workload in ("kv-set", "topk-collision-high"):
            setup, batch = runner.bounds(workload, 1024, "source-v1")
            check("source_v1_" + workload, (setup, batch) == (1048576, 256 if workload == "kv-set" else 512)
                  and (512 * 1024 * 1024 - setup - 4 * batch) // batch == (2093052 if workload == "kv-set" else 1046524))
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
        pending = copy.deepcopy(contract)
        pending["execution_enabled"], pending["static_reviews"] = True, []
        check("missing_second_static_review_rejected", rejects(stream.execution_guard, pending))
        pending = copy.deepcopy(contract)
        pending["execution_enabled"] = True
        pending["static_reviews"] = [{"reviewer": "synthetic-one", "status": "complete_no_static_blocker"},
                                     {"reviewer": "synthetic-two", "status": "complete_no_static_blocker"}]
        pending["static_review_sources"] = {}
        check("reviewed_source_hash_mismatch_rejected", rejects(stream.execution_guard, pending))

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
        with tempfile.TemporaryDirectory(prefix="topk-cow-preflight-") as temporary:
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
            check("exact_six_changed_paths", sorted(paths) == sorted(contract["candidate_changed_paths"]) and len(paths) == 6,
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
        staged_gate_checks(contract, check)
        mechanism_row_checks(contract, check)
        oracle_checks(contract, check, git)
        receipt_checks(contract, check)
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
