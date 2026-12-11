"""Source-only author comparison of Zero R2 helpers; never imports any runtime helper."""
import ast
import copy
import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT = Path("/workspace/scratch/pr158-recovery-20261211-9b")
OLD = ROOT / "recovery/current-zero-native-ci-r1"
NEW = ROOT / "recovery/current-zero-native-ci-r2"
REPO = ROOT / "repo"
OLD_RECEIPT = "29087071c414078989cef1cb9b0cd61a9b686e0a314cbe690fdd79cdd2e5f8e6"
LOCAL_PARENT = "d9799c366735f9db289adb74344092511b505774"
LOCAL_CANDIDATE = "d845e98a69bcbbdaedafbb520e3759067b4c6641"
PUBLIC_PARENT = "6d121a9a23a6c22a926ab6d45cfc436f032bd1bb"
OLD_PUBLIC_CANDIDATE = "a5cebd9d8f07ab8cdb3577bcfa6aedb56d7042a4"
TREE = "87c015a082c705df0d41c9e73d285b4f5a8aa9ab"

def sha(data):
    return hashlib.sha256(data).hexdigest()

def read(path):
    return json.loads(path.read_text())

def git(*args):
    return subprocess.run(["git", "-C", str(REPO), *args],
                          check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE).stdout

assert sha((OLD / "source-receipt.json").read_bytes()) == OLD_RECEIPT
old_pins, new_pins = read(OLD / "source-pins.json"), read(NEW / "source-pins.json")
assert len(old_pins) == len(new_pins) == 14
old_workflow, new_workflow = "pr158-current-zero-native-ci-r1.yml", "pr158-current-zero-native-ci-r2.yml"
assert set(new_pins) == (set(old_pins) - {old_workflow}) | {new_workflow}
for directory, pins in ((OLD, old_pins), (NEW, new_pins)):
    for name, digest in pins.items():
        assert sha((directory / name).read_bytes()) == digest, (directory, name)

unchanged = [
    "analyze.py", "controls/driver.rs", "controls/run.py", "controls/summary.py",
    "native-pair-gates.py", "ordinary/driver.rs", "ordinary/run.py",
    "ordinary/summary.py", "owned.py",
]
for name in unchanged:
    assert (OLD / name).read_bytes() == (NEW / name).read_bytes(), name
labels = {
    "build.py": ("pr158-current-zero-native-normal-ci-r1", "pr158-current-zero-native-normal-ci-r2"),
    "ci.py": ("pr158-current-zero-native-ci-research-r1", "pr158-current-zero-native-ci-research-r2"),
}
code_results = {}
for name, (old_label, new_label) in labels.items():
    old_text, new_text = (OLD / name).read_text(), (NEW / name).read_text()
    assert old_text.count(old_label) == new_text.count(new_label) == 1
    assert new_text.replace(new_label, old_label) == old_text, name
    assert ast.dump(ast.parse(new_text.replace(new_label, old_label)), include_attributes=False) == ast.dump(ast.parse(old_text), include_attributes=False)
    code_results[name] = {"only_label_change": True, "whole_normalized_bytes_equal": True}
for name in sorted(p for p in new_pins if p.endswith(".py")):
    ast.parse((NEW / name).read_text(), filename=name)

old_plan, new_plan = read(OLD / "plan.json"), read(NEW / "plan.json")
normal = copy.deepcopy(new_plan)
normal["schema"] = "pr158-current-zero-native-ci-initial-plan-r1"
assert normal == old_plan
assert new_plan["schema"] == "pr158-current-zero-native-ci-initial-plan-r2"
assert new_plan["timing"] == {"blocks": 3, "max_ms": 60000, "min_batches": 1000, "ms": 1500, "seed": 158, "timeout": 120}
assert new_plan["expected_cells"] == {"active_controls": 162, "ordinary": 162, "total": 324}
assert len(new_plan["correctness"]) == len(new_plan["normal_builds"]) == 4
assert [p["context"] for p in new_plan["controls"]] == ["none", "lru", "lfu", "lrm", "watch_other", "observer", "search_match", "search_other", "search_other_query"]
assert len(new_plan["roles"]) == 3
assert sum(len(x["workloads"]) for x in new_plan["ordinary"]) * 3 * 3 == 162
assert sum(len(x["workloads"]) for x in new_plan["controls"]) * 3 * 3 == 162

old_contract, new_contract = read(OLD / "source-contract.json"), read(NEW / "source-contract.json")
remote = new_contract["roles"]["candidate"]["head"]
assert re.fullmatch("[0-9a-f]{40}", remote) and remote != OLD_PUBLIC_CANDIDATE
assert new_contract["roles"]["parent"] == old_contract["roles"]["parent"]
assert new_contract["roles"]["parent"]["head"] == PUBLIC_PARENT
expected = copy.deepcopy(old_contract)
expected["schema"] = "pr158-current-zero-native-source-contract-r2"
expected["roles"]["candidate"].update(head=remote, local_content_revision=LOCAL_CANDIDATE, tree=TREE)
expected["roles"]["candidate"]["files"]["src/native/search/order.rs"] = {
    "bytes": 66694, "sha256": "fa254279eaf616f527e51625006923d446d784cd6be904235586c438ea573938"}
assert new_contract == expected
assert git("rev-parse", LOCAL_CANDIDATE + "^").strip().decode() == LOCAL_PARENT
assert git("rev-parse", LOCAL_CANDIDATE + "^{tree}").strip().decode() == TREE
source_files = {}
for role, spec in new_contract["roles"].items():
    assert len(spec["files"]) == 13
    local = spec["local_content_revision"]
    assert git("rev-parse", local + "^{tree}").strip().decode() == spec["tree"]
    source_files[role] = {}
    for name, wanted in spec["files"].items():
        data = git("show", local + ":" + name)
        assert {"bytes": len(data), "sha256": sha(data)} == wanted, (role, name)
        source_files[role][name] = {"git_blob": git("rev-parse", local + ":" + name).strip().decode(), **wanted}
for name in ("src/byte_memory/singleton_routing_tests.rs", "src/native/search/order/tests.rs"):
    assert source_files["parent"][name] == source_files["candidate"][name]
assert new_plan["common_oracle_configuration"]["default-fixed"]["expected_compiled"] == 0
assert new_plan["common_oracle_configuration"]["all"]["expected_compiled"] == 7
assert len(new_plan["common_oracle_configuration"]["all"]["required_ok"]) == 7
assert new_plan["common_oracle_configuration"]["default-fixed"]["explicitly_absent"] == new_plan["common_oracle_configuration"]["all"]["required_ok"]

old_flow, new_flow = read(OLD / old_workflow), read(NEW / new_workflow)
flow_text = (NEW / new_workflow).read_text()
flow_normal = flow_text.replace("pr158-current-zero-native-ci-r2", "pr158-current-zero-native-ci-r1").replace("pr158_current_zero_native_ci_r2", "pr158_current_zero_native_ci_r1").replace(remote, OLD_PUBLIC_CANDIDATE).replace("PR158 current7b Zero-generation no-inline-hint Native research R2", "PR158 current7b Zero-generation Native correctness and O3 research")
assert json.loads(flow_normal) == old_flow
assert new_flow["jobs"]["native"]["runs-on"] == "ubuntu-24.04"
assert new_flow["jobs"]["native"]["timeout-minutes"] == 90
product_checkout = new_flow["jobs"]["native"]["steps"][1]["with"]
assert product_checkout["ref"] == remote and product_checkout["fetch-depth"] == 2
assert product_checkout["sparse-checkout"] == "/*\n!/research/"

proof = {
    "schema": "pr158-current-zero-native-ci-r2-author-static-proof",
    "state": "source-only; no runtime helper import or execution",
    "input_source_receipt_sha256": OLD_RECEIPT,
    "r1_actual_evidence_scope": "Retained as historical controls and motive only; not R2 correctness or performance.",
    "actual_compiles": 0, "actual_tests": 0, "actual_products": 0, "actual_cells": 0,
    "public_source_pair": {role: {k: v for k, v in spec.items() if k != "files"} for role, spec in new_contract["roles"].items()},
    "remote_identity_provenance": "Supplied by root publication; local content tree and 13 critical files verified. Actual CI must verify public head/tree/direct parent.",
    "critical_source_files": source_files,
    "input_and_output_pins": 14,
    "unchanged_runtime_files": {name: new_pins[name] for name in unchanged},
    "normalized_code": code_results,
    "all_python_ast_parsed": True,
    "plan_only_schema_label_changed": True,
    "all_timing_order_denominator_threshold_and_later_stage_fields_unchanged": True,
    "whole_native_suite_command_byte_identical": True,
    "zero_common_required": {"default-fixed": 0, "all": 7, "off_feature_means_absent_not_passed": True},
    "three_actual_ack_tests_still_required_each_gate": True,
    "normal_features_profiles_and_four_build_procedure_unchanged": True,
    "workflow_only_names_paths_and_candidate_ref_changed": True,
    "workflow_must_be_published_twice": [".github/workflows/" + new_workflow, "tools/research/pr158_current_zero_native_ci_r2/" + new_workflow],
    "expected_cells": new_plan["expected_cells"],
    "default_and_full_source_effects_separate": True,
    "performance_accepted": False,
}
output = NEW / "author-static-proof.json"
assert not output.exists()
output.write_text(json.dumps(proof, indent=2, sort_keys=True) + "\n")
print(json.dumps({"complete": True, "proof": str(output), "sha256": sha(output.read_bytes()), "source_files": 26, "cells_planned": 324, "actual_cells": 0}))
