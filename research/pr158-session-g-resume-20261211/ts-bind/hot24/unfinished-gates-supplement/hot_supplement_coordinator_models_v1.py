#!/usr/bin/env python3
"""Focused coordinator models; no original report, archive or product access."""
import argparse
import copy
import hashlib
import importlib.util
import json
from pathlib import Path
import re
import sys
from types import SimpleNamespace

sys.dont_write_bytecode = True


def identity(path):
    raw = path.read_bytes()
    return {"path": str(path), "bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--coordinator", required=True, type=Path)
    parser.add_argument("--coordinator-sha256", required=True)
    parser.add_argument("--source-contract", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    if args.output.exists():
        raise ValueError("exclusive first model output required")
    checked = identity(args.coordinator)
    if checked["sha256"] != args.coordinator_sha256:
        raise ValueError("frozen coordinator changed")
    sys.path.insert(0, str(args.coordinator.parent))
    spec = importlib.util.spec_from_file_location("tested_supplement_coordinator", args.coordinator)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    contract_body = args.source_contract.read_bytes()
    if hashlib.sha256(contract_body).hexdigest() != module.CONTRACT_SHA:
        raise ValueError("the unchanged source contract is not frozen f429")
    contract = json.loads(contract_body)
    cases, assertion_count = [], 0

    def check(value, label):
        nonlocal assertion_count
        assertion_count += 1
        if not value:
            raise ValueError(label)

    def case(name, function, reject=None):
        row = dict(name=name, expected="reject" if reject else "accept", passed=False)
        try:
            value = function()
            row.update(actual="accept", result=value, passed=reject is None)
        except ValueError as error:
            row.update(actual="semantic_rejection", error=str(error),
                       passed=reject is not None and re.search(reject, str(error)) is not None)
        except Exception as error:
            row.update(actual="unexpected_fixture_exception", error=repr(error))
        cases.append(row)

    class Objects:
        new_entries = 0
        def __init__(self, body=contract_body): self.body = body; self.calls = []
        def blob(self, commit, path):
            self.calls.append((commit, path))
            return self.body
        def prepare_digests(self, *args): raise AssertionError("closed source hash pipeline must not run")

    class Source:
        def __init__(self, evidence, objects, source_identity):
            self.report = dict(complete=False, study_verified=False, builds={}, aliases={}, unknown=[])
            self.commands, self.checks = {}, 0
        def run(self): raise AssertionError("closed full Source.run must not run")
        def study(self): raise AssertionError("closed study must not rerun")
        def inherited(self): raise AssertionError("closed helper gate must not rerun")
        def build(self, arm): raise ValueError("synthetic unfinished build failure")

    source_identity = {"active_sha": module.ACTIVE}
    def first_fixture():
        source = dict(study_verified=True, complete=False, source_commit=module.ACTIVE,
            source_tree="a" * 40, prepared_sha="b" * 40, measurement_sha256="c" * 64,
            study_files=2760, study_root="/synthetic/study", output_root="/synthetic/results",
            work_root="/synthetic/work", inherited_helpers={"sentinel": {"sha256": "d" * 64}},
            source_bound_proof={"synthetic": True}, builds={}, aliases={}, unknown=["preserved old failure"])
        first = dict(identity=copy.deepcopy(source_identity), source=source,
            commands={"original_commands": {"source-preflight-command": {
                "started": True, "finished": True, "launch": {"pid": 37}, "completion": {"exit_code": 0, "pid": 37}}},
                "started_count": 1, "completed_count": 1, "failures": []},
            verification_errors=[{"scope": "source_or_build", "error":
                "ValueError('producer compiler view agrees with independent original argv parse')"}],
            metrics={"counts": {"present_observations": 0}, "cells": [], "negative_cells": [], "sentinel_number": 3.25})
        return first

    def evidence_for(first, corrupt_member=None):
        def original_json(path):
            folder, name = path.rsplit("/", 1)
            field = "launch" if name == "command.json" else "completion"
            value = copy.deepcopy(first["commands"]["original_commands"][folder][field])
            if path == corrupt_member:
                value["pid"] = 999
            return value
        return SimpleNamespace(first_report=first, json=original_json, report=lambda: {"member_failures": {}})

    def restore(mutate=None, bad_contract=False):
        first = first_fixture()
        if mutate: mutate(first)
        evidence = evidence_for(first)
        objects = Objects(b"bad" if bad_contract else contract_body)
        result = module.restore_closed_source(evidence, objects, source_identity, Source, check)
        check(result.report["complete"] is False and result.report["builds"] == {} and result.report["aliases"] == {},
              "no incomplete arm/compiler/ELF proof promoted")
        result.helpers["sentinel"]["sha256"] = "changed"
        check(first["source"]["inherited_helpers"]["sentinel"]["sha256"] == "d" * 64,
              "restored helper copy cannot mutate first report")
        check(len(objects.calls) == 1, "only exact small original contract Git body requested")
        return {"inherited_fields": len(result.report["inherited_proofs"]["fields"]), "closed_pipeline_rerun": False}

    case("restore-closed-only-no-original-mutation", restore)
    for name, mutate, pattern in (
        ("wrong-original-identity", lambda x: x["identity"].update(active_sha="0" * 40), "exact original published identity"),
        ("study-was-not-closed", lambda x: x["source"].update(study_verified=False), "first study proof closed"),
        ("unfinished-arm-cannot-be-inherited", lambda x: x["source"]["builds"].update(baseline={"complete": True}), "first study proof closed"),
        ("unexpected-old-failure", lambda x: x["verification_errors"].append({"scope": "other"}), "representation failure"),
        ("preflight-missing-finish", lambda x: x["commands"]["original_commands"]["source-preflight-command"].update(finished=False), "preflight process was actually closed")):
        case(name, lambda m=mutate: restore(m), pattern)
    case("wrong-source-contract-body", lambda: restore(bad_contract=True), "unchanged exact original Git contract")

    def roster_fixture():
        cells, plan = [], contract["measurement"]
        for index in range(len(plan["cells_in_order"])):
            stages = {}
            for phase in ("aa", "ab"):
                rows = []
                for pair, order in enumerate(plan["pair_order"]):
                    for position, role in enumerate(order):
                        rows.append(dict(directory=f"cells/{index:02d}/{phase}/pair-{pair}-{position}-{role}",
                            pair=pair, position=position, role=role, phase=phase,
                            actual_arm=plan[phase + "_roles"][role], present=not (phase == "ab" and index in (15, 16, 17))))
                stages[phase] = {"observations": rows}
            cells.append({"stages": stages})
        return {"cells": cells}, plan

    def roster_case(change=None):
        value, plan = roster_fixture()
        if change: change(value)
        result = list(module.present_roster(value, plan, check))
        check(len(result) == 540, "only the synthetic executed 540 slots are selected")
        check(not any(index in (15, 16, 17) and phase == "ab" for index,phase,*rest in result),
              "the 36 original absent slots do not get proofs")
        return {"declared": 576, "present": len(result), "absent": 36}

    case("all-576-preserved-only-540-selected", roster_case)
    case("absent-slot-cannot-disappear", lambda: roster_case(lambda x:x["cells"][15]["stages"]["ab"]["observations"].pop()),
         "576 original observation slots")
    case("duplicate-slot-cannot-replace-missing", lambda: roster_case(lambda x:x["cells"][0]["stages"]["aa"]["observations"].append(
         x["cells"][0]["stages"]["aa"]["observations"][0])), "unique first observation slot")
    case("different-source-arm-cannot-fill-slot", lambda: roster_case(lambda x:x["cells"][0]["stages"]["aa"]["observations"][0].update(actual_arm="wrong")),
         "original numeric slot identity")

    for surface, roles in module.PROCESS_PATHS.items():
        def process_case(s=surface, paths=roles):
            folder = "cells/00/aa/pair-0-0-candidate"
            processes = {folder+"/"+suffix: {"pid": index+5, "binary": {"sha256": "e"*64, "bytes": 1024}}
                         for index, (role, suffix) in enumerate(paths.items())}
            processes[folder+"/ignored-reopen"] = {"pid": 999, "binary": {"sha256": "f"*64, "bytes": 9999}}
            members = []
            def body(name): members.append(name); return {"sha256": "b"*64}
            result = module.actual_process_refs(SimpleNamespace(processes=processes), SimpleNamespace(body=body), folder, {"surface": s})
            check(set(result) == set(paths) and len(members) == len(paths), "only exact timed roles receive complete ELF proofs")
            check(all(x["verified"] and x["completion_sha256"] == "b"*64 for x in result.values()),
                  "actual process completion identity carried into every source gate")
            return {"surface": s, "roles": sorted(result)}
        case("actual-role-proof/"+surface, process_case)

    def source_failure(mutate_metrics=False):
        first = first_fixture()
        evidence = evidence_for(first)
        report = {"verification_errors": []}
        def forbidden(*args, **kwargs): raise AssertionError("functional/schedule must not execute after unfinished source")
        def overlay(metrics, refs, *, source_complete):
            check(source_complete is False and refs == {}, "source failure cannot promote outer proofs")
            if mutate_metrics: metrics["sentinel_number"] = 9.75
            return {"receipt": {"unresolved_cells": [{"scope": "original source unknown"}], "stage_gate_patches": []}, "metrics_for_schedule": metrics}
        modules = {"source": SimpleNamespace(Sources=Source), "functional": SimpleNamespace(Functional=forbidden),
                   "outer": SimpleNamespace(schedule=forbidden), "overlay": SimpleNamespace(gate_overlay=overlay)}
        module.run_gates(evidence, Objects(), source_identity, modules, report, check)
        check(report["complete_hot_evidence"] is False and report["executed_observations_outer_gates_complete"] is False,
              "unfinished source cannot be reported complete")
        return {"first_failure_retained": True, "function_or_schedule_executed": False}

    case("source-failure-keeps-outer-scope-unknown", source_failure)
    case("gate-overlay-cannot-mutate-first-numbers", lambda: source_failure(True), "numerical report remains byte-canonically unchanged")

    def stage_proof(unknown=False):
        first = {"cells": [{"index": 0, "stages": {"aa": {"present": True}, "ab": {"present": True}}}]}
        patches = {"stage_gate_patches": [{"cell": 0, "phase": phase, "present": True,
                    "outer_gates": None if phase == "ab" and unknown else True} for phase in ("aa", "ab")]}
        value = module.present_stage_proofs(first, patches, check)
        check(value["complete"] is (not unknown), "present AB process-proof unknown cannot become all-complete")
        return value
    case("all-present-outer-stage-proofs-required", stage_proof)
    case("present-AB-unknown-not-promoted", lambda: stage_proof(True))
    def final_error():
        negatives = [{"cell": 11, "phase": "ab", "adverse": {"p99_us": 1.16}}]
        value = dict(verification_errors=[{"scope": "close"}], audit_verified=True,
                     complete_hot_evidence=True, all_frozen_hot_gates_passed=True,
                     executed_observations_outer_gates_complete=True,
                     eligible_adverse_cells=copy.deepcopy(negatives), preserved_negative_cells=copy.deepcopy(negatives))
        module.invalidate_on_error(value)
        check(value["eligible_adverse_cells"] == [] and value["preserved_negative_cells"] == negatives
              and value["executed_observations_outer_gates_complete"] is False,
              "close failure retracts eligibility and retains every original adverse number")
        return {"eligibility_retracted": True, "original_negative_retained": True}
    case("late-close-error-retracts-derived-eligibility", final_error)
    def command_binding(corrupt=False):
        first = first_fixture()
        evidence = evidence_for(first, "source-preflight-command/completion.json" if corrupt else None)
        bound, receipt = module.bind_original_commands(evidence, check)
        check(bound is first["commands"] and receipt["bound_member_references"] == 2,
              "original command union is reused without copying or reparsing another union")
        return receipt
    case("exact-original-command-member-bindings", command_binding)
    case("changed-command-member-cannot-inherit-proof", lambda: command_binding(True), "exact original member identity")
    result = dict(schema="session-g.ts-hot.coordinator-focused-models.v1", passed=all(x["passed"] for x in cases),
                  cases=cases, case_count=len(cases), assertion_count=assertion_count,
                  real_original_report_read=False, original_artifact_read=False, product_executed=False,
                  closed_model_suites_rerun=False, coordinator=checked, source_contract=identity(args.source_contract),
                  model=identity(Path(__file__)), source_contract_scope="unchanged source f429, no actual performance input")
    with args.output.open("x") as stream:
        json.dump(result, stream, sort_keys=True, indent=2)
        stream.write("\n")
    print(json.dumps({"passed": result["passed"], "case_count": len(cases), "assertions": assertion_count,
                      "failures": [x["name"] for x in cases if not x["passed"]]}))
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
