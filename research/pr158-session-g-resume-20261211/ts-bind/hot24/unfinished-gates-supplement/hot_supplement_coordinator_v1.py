#!/usr/bin/env python3
"""Complete only the first Hot24 audit's unfinished outer proof gates.

The exact first report is inherited, never regenerated. No metric function,
whole-inventory sweep, ELF body hash, product or benchmark is run here.
"""
import argparse
import copy
import datetime as dt
import hashlib
import importlib.util
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
from hot_evidence_v1 import decode_json, file_identity, need, sha

FIRST_SHA = "83057878b5571f0c94e8951830d6358f3f4386f6badfc4029eba1a3952c3dbf8"
IDENTITY_SHA = "01cb274cff8733c27891dec5fc9452455b163bb203ea244c90975acf79ede0fe"
CACHE_SHA = "81cb1a4271e92f192c0d8aa3fe942ff117aee40a7ff607aa73d533b96ddc346a"
DIAGNOSTIC_SHA = "3b5af71bc8976f023b45db79446bc5d3c5c9d73836e47ab31f089d7999dd40d9"
INVENTORY_SHA = "ce951625d0b2037b992caeb604b1816c4b69e640d305946a557e8e6164ce3b04"
ACTIVE = "89db6ef49da2953918b285b357b24cb4c4d3a13b"
CONTRACT_SHA = "f4295bb1dfc0665bbbe9d33c5c9f2d68fddea5fe34b09ebda70010aa5d7265c6"
PREFIX = "research/pr158-session-g/ts-bind-hot-study-20261211/"
PROCESS_PATHS = {
    "commands": {"embedded": "measurement"},
    "native": {"embedded": "measurement"},
    "tcp": {"service": "server-initial", "client": "measurement"},
    "tcp-two-nodes": {"coordinator": "coordinator-initial", "peer": "peer-initial", "client": "measurement"},
}


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def pinned_json(path, expected):
    raw = Path(path).read_bytes()
    need(sha(raw) == expected, "exact supplemental metadata: " + str(path))
    return decode_json(raw)


def load(path, expected, name):
    need(file_identity(path)["sha256"] == expected, "exact supplemental module: " + name)
    spec = importlib.util.spec_from_file_location(name, path)
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


def restore_closed_source(evidence, objects, identity, source_class, check):
    """Restore only first-pass proof scopes that actually finished before failure."""
    first, old = evidence.first_report, evidence.first_report["source"]
    check(first["identity"] == identity and identity["active_sha"] == ACTIVE,
          "supplement inherits the exact original published identity")
    check(old["study_verified"] is True and old["complete"] is False
          and old["source_commit"] == ACTIVE and not old["builds"] and not old["aliases"],
          "first study proof closed; no uncompleted arm/compiler proof is inherited")
    check(first["verification_errors"] == [{"scope": "source_or_build", "error":
          "ValueError('producer compiler view agrees with independent original argv parse')"}],
          "only the preserved exact representation failure is resumed")
    raw = objects.blob(ACTIVE, PREFIX + "contract.json")
    check(sha(raw) == CONTRACT_SHA, "source configuration is the unchanged exact original Git contract")
    source = source_class(evidence, objects, identity)
    source.cfg = decode_json(raw)
    source.study_root, source.output_root, source.work = (old[x] for x in ("study_root", "output_root", "work_root"))
    fields = ("study_verified", "source_commit", "source_tree", "prepared_sha", "measurement_sha256",
              "study_files", "study_root", "output_root", "work_root", "inherited_helpers", "source_bound_proof")
    source.report.update({key: copy.deepcopy(old[key]) for key in fields})
    source.helpers = copy.deepcopy(old["inherited_helpers"])
    row = first["commands"]["original_commands"]["source-preflight-command"]
    completion = evidence.json("source-preflight-command/completion.json")
    check(completion == row["completion"] and row["started"] and row["finished"] and completion["exit_code"] == 0,
          "source preflight process was actually closed in first pass")
    source.commands["source-preflight-command"] = completion
    source.report["inherited_proofs"] = dict(first_report_sha256=FIRST_SHA,
        fields=list(fields), source_preflight_command="source-preflight-command",
        original_failure=copy.deepcopy(first["verification_errors"]),
        scope="exact study/auth/helpers and existing digest cache; arm compilation/ELF remains unfinished")
    return source


def actual_process_refs(functional, evidence, folder, cell):
    result = {}
    for role, suffix in PROCESS_PATHS[cell["surface"]].items():
        directory = folder + "/" + suffix
        process = functional.processes[directory]
        binary = process["binary"]
        member = directory + "/completion.json"
        body = evidence.body(member)
        result[role] = dict(verified=True, pid=process["pid"], sha256=binary["sha256"], bytes=binary["bytes"],
                            process_directory=directory, completion_member=member,
                            completion_sha256=body["sha256"])
    return result


def present_roster(first_metrics, plan, check):
    """Preserve all original slots; no absent observation is inferred as zero."""
    expected = [(i, phase, pair, position, role,
                 f"cells/{i:02d}/{phase}/pair-{pair}-{position}-{role}")
                for i, _ in enumerate(plan["cells_in_order"]) for phase in ("aa", "ab")
                for pair, order in enumerate(plan["pair_order"]) for position, role in enumerate(order)]
    originals = {}
    for cell in first_metrics["cells"]:
        for phase in ("aa", "ab"):
            for row in cell["stages"][phase]["observations"]:
                check(row["directory"] not in originals, "unique first observation slot")
                originals[row["directory"]] = row
    check(set(originals) == {x[-1] for x in expected}, "all frozen 576 original observation slots retained")
    for i, phase, pair, position, role, folder in expected:
        row = originals[folder]
        arm = plan[phase + "_roles"][role]
        check(row["pair"] == pair and row["position"] == position and row["role"] == role
              and row["phase"] == phase and row["actual_arm"] == arm,
              "original numeric slot identity matches unchanged actual source roster")
        if row["present"]:
            yield i, phase, pair, position, role, folder, arm


def functional_gates(evidence, source, functional_class, first_metrics, report, check):
    functional = functional_class(evidence, source.report, source.cfg)
    result = dict(oracle=None, native_controls=[], observations=[], errors=functional.errors,
                  untimed_gate=False, newly_checked_scope="functional semantics and actual process/ELF binding")
    report["functional"] = result
    try:
        evidence.phase = "functional/untimed"
        result["oracle"] = functional.oracle_control()
        original_rows = []
        for arm in ("baseline", "candidate"):
            for index, cell in enumerate(source.cfg["measurement"]["native_control"]["functional_cases"]):
                folder = f"untimed/native-{arm}-{index}"
                value = functional.kv(folder, cell, arm, cell["ms"], untimed=True)
                result["native_controls"].append(dict(directory=folder, **value))
                original_rows.append(evidence.json(folder + "/result.json"))
        untimed = evidence.json("untimed/result.json")
        ids = {arm: source.report["aliases"][arm + "/native-driver"]["sha256"] for arm in ("baseline", "candidate")}
        check(untimed["complete"] is True and untimed["not_performance"] is True
              and untimed["native_controls"] == original_rows and untimed["actual_native_elf_sha256"] == ids
              and untimed["identity_equal"] is (len(set(ids.values())) == 1),
              "original four Native controls are all source-bound and untimed")
        result["untimed_gate"] = True
    except Exception as error:
        functional.errors.append(dict(directory="untimed", error=repr(error)))
    refs = {}
    plan = source.cfg["measurement"]
    for i, phase, pair, position, role, folder, arm in present_roster(first_metrics, plan, check):
        evidence.phase = "functional/" + folder
        ref = dict(source_arm=arm, independent_functional_gate=None, source_gate=None)
        refs[folder] = ref
        try:
            row = evidence.json(folder + "/result.json")
            check(row["pair"] == pair and row["position"] == position and row["role"] == role
                  and row["phase"] == phase and row["actual_source"] == source.cfg["products"][arm]["sha"],
                  "new functional gate retains exact first observation source/position")
            cell = plan["cells_in_order"][i]
            method = functional.kv if cell["facet"] == "idle-kv" else functional.ts
            value = method(folder, cell, arm, plan[phase + "_ms"])
            binary = value.pop("binary")
            process_refs = actual_process_refs(functional, evidence, folder, cell)
            ref.update(independent_functional_gate=True, source_gate=True,
                       elf_identity={key: binary[key] for key in ("sha256", "bytes", "role", "source_arm")},
                       verified_process_elfs=process_refs)
            result["observations"].append(dict(directory=folder, complete=True, **value))
        except Exception as error:
            ref.update(independent_functional_gate=False, source_gate=False)
            functional.errors.append(dict(directory=folder, error=repr(error)))
            result["observations"].append(dict(directory=folder, complete=False, error=repr(error)))
        if len(refs) % 24 == 0:
            print(json.dumps({"stage": "supplement_functional", "attempted_observations": len(refs),
                              "errors": len(functional.errors)}), flush=True)
    result["checks"] = functional.checks
    result["observed_complete"] = sum(x["complete"] for x in result["observations"])
    return functional, refs


def present_stage_proofs(first_metrics, receipt, check):
    expected = {(cell["index"], phase): stage["present"] for cell in first_metrics["cells"]
                for phase, stage in cell["stages"].items()}
    rows = receipt["stage_gate_patches"]
    actual = {(row["cell"], row["phase"]): row for row in rows}
    check(len(actual) == len(rows) and set(actual) == set(expected),
          "all original stage proof slots remain present exactly once")
    check(all(actual[key]["present"] is present for key, present in expected.items()),
          "new stage gate preserves original executed versus absent state")
    present = [key for key, value in expected.items() if value]
    unresolved = [dict(cell=key[0], phase=key[1], outer_gates=actual[key]["outer_gates"])
                  for key in present if actual[key]["outer_gates"] is not True]
    return dict(original_present_stages=len(present), unresolved_present_stages=unresolved,
                complete=bool(present) and not unresolved)


def invalidate_on_error(report):
    if report["verification_errors"]:
        report.update(audit_verified=False, complete_hot_evidence=False, all_frozen_hot_gates_passed=False,
                      executed_observations_outer_gates_complete=False, eligible_adverse_cells=[])


def bind_original_commands(evidence, check):
    commands = evidence.first_report["commands"]
    records = commands["original_commands"]
    for folder, row in records.items():
        check(row["started"] and row["finished"], "original complete command remains closed")
        for field, suffix in (("launch", "command.json"), ("completion", "completion.json")):
            actual = evidence.json(folder + "/" + suffix)
            check(actual == row[field], "inherited command dictionary matches exact original member identity")
    check(len(records) == commands["started_count"] == commands["completed_count"] and not commands["failures"],
          "all original command starts and completions have exact member bindings")
    return commands, dict(commands=len(records), bound_member_references=2 * len(records),
                          scope="exact original JSON member SHA/size via inherited bytes or necessary selected stream; no command-union or stderr rescan")


def run_gates(evidence, objects, identity, modules, report, check):
    first = evidence.first_report
    original_metrics_hash = sha(canonical(first["metrics"]))
    source = restore_closed_source(evidence, objects, identity, modules["source"].Sources, check)
    report["source"] = source.report
    functional, refs = None, {}
    try:
        for arm in ("baseline", "candidate"):
            evidence.phase = "source/" + arm
            source.build(arm)
            print(json.dumps({"stage": "supplement_source_arm", "arm": arm, "complete": True}), flush=True)
        evidence.phase = "source/finish"
        source.finish()
    except Exception as error:
        source.report["unknown"].append(repr(error))
        report["verification_errors"].append(dict(scope="unfinished_source_or_ELF", error=repr(error)))
    if source.report["complete"]:
        functional, refs = functional_gates(evidence, source, modules["functional"].Functional,
                                             first["metrics"], report, check)
        if functional.errors:
            report["verification_errors"].append(dict(scope="new_functional", failures=len(functional.errors)))
    else:
        report["functional"] = dict(untimed_gate=False, observations=[], errors=[],
                                    unknown="source/compiler/ELF remains unfinished; no semantic fallback")
    overlay = modules["overlay"].gate_overlay(first["metrics"], refs, source_complete=source.report["complete"])
    report["gate_overlay"] = overlay["receipt"]
    stage_proofs = present_stage_proofs(first["metrics"], overlay["receipt"], check)
    report["executed_stage_proofs"] = stage_proofs
    check(sha(canonical(first["metrics"])) == original_metrics_hash,
          "complete first numerical report remains byte-canonically unchanged")
    report["inherited_numeric_canonical_sha256"] = original_metrics_hash
    if source.report["complete"] and functional is not None:
        try:
            evidence.phase = "global-schedule"
            bound_commands, command_receipt = bind_original_commands(evidence, check)
            report["inherited_command_bindings"] = command_receipt
            report["schedule"] = modules["outer"].schedule(evidence, source, functional,
                overlay["metrics_for_schedule"], bound_commands, first["original_terminal_state"], check)
        except Exception as error:
            report["verification_errors"].append(dict(scope="new_global_schedule", error=repr(error)))
    evidence_report = evidence.report()
    check(not evidence_report.get("member_failures"), "no supplemental selected member failure may be ignored")
    check(objects.new_entries == 0, "existing complete original source cache is inherited without new source digest work")
    report["new_gate_checks"] = dict(source=source.checks, functional=0 if functional is None else functional.checks)
    completed = (not report["verification_errors"] and source.report["complete"]
                 and report["functional"].get("untimed_gate") is True and "schedule" in report
                 and stage_proofs["complete"]
                 and report["functional"].get("observed_complete") == first["metrics"]["counts"]["present_observations"])
    report["executed_observations_outer_gates_complete"] = completed
    report["executed_outer_gates_count"] = report["functional"].get("observed_complete", 0)
    report["observed_source_ELF_aliases"] = len(source.report["aliases"])
    report["observed_unique_ELF_bodies"] = source.report.get("actual_elf_bodies")
    report["preserved_original_counts"] = copy.deepcopy(first["metrics"]["counts"])
    report["preserved_negative_cells"] = copy.deepcopy(first["metrics"]["negative_cells"])
    report["unresolved_cells"] = copy.deepcopy(overlay["receipt"]["unresolved_cells"])
    report["eligible_adverse_cells"] = ([x for x in report["preserved_negative_cells"]
        if x["phase"] == "ab" and overlay["metrics_for_schedule"]["cells"][x["cell"]]["stages"][x["phase"]]["recomputed"]["independent_complete"]]
        if completed else [])
    report["complete_hot_evidence"] = completed and not report["unresolved_cells"]
    report["all_frozen_hot_gates_passed"] = report["complete_hot_evidence"] and not report["preserved_negative_cells"]
    report["audit_verified"] = not report["verification_errors"]
    report["decision"] = "HOLD: no further experiment or adoption authorized by this supplemental audit"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--freeze", required=True, type=Path)
    parser.add_argument("--freeze-sha256", required=True)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--ledger", required=True, type=Path)
    args = parser.parse_args()
    need(not args.output.exists() and not args.ledger.exists()
         and args.output.resolve() != args.ledger.resolve(), "fresh separate supplemental output and read ledger")
    report = dict(schema="session-g.ts-hot.unfinished-gates-supplement.v1", started_at=dt.datetime.now(dt.timezone.utc).isoformat(),
                  audit_verified=False, complete_hot_evidence=False, all_frozen_hot_gates_passed=False,
                  executed_observations_outer_gates_complete=False, adopt=False,
                  metrics_recomputed=False, full_inventory_rescanned=False, original_report_replaced=False,
                  product_executed=False, measurements_rerun=False, verification_errors=[],
                  frozen_contract={"path": str(args.freeze), "sha256": args.freeze_sha256})
    evidence, objects = None, None
    counts = dict(coordinator=0, native_git=0)
    def check(value, text):
        counts["coordinator"] += 1
        need(value, text)
    try:
        freeze = pinned_json(args.freeze, args.freeze_sha256)
        check(freeze["ready_for_actual_supplement"] is True, "prospective supplemental review must be frozen complete")
        check(file_identity(Path(__file__))["sha256"] == freeze["modules"]["coordinator"]["sha256"],
              "actual coordinator is the separately frozen implementation")
        modules = {}
        for name, item in freeze["modules"].items():
            if name != "coordinator":
                modules[name] = load(item["path"], item["sha256"], "hot_supplement_" + name)
        inputs = freeze["inputs"]
        check(inputs["first_report"]["sha256"] == FIRST_SHA and inputs["diagnostic"]["sha256"] == DIAGNOSTIC_SHA
              and inputs["inventory_sha256"] == INVENTORY_SHA and inputs["identity"]["sha256"] == IDENTITY_SHA
              and inputs["source_cache"]["sha256"] == CACHE_SHA, "exact separate first-pass and diagnostic provenance")
        identity = pinned_json(inputs["identity"]["path"], IDENTITY_SHA)
        evidence = modules["evidence"].SupplementalEvidence(first_report_path=inputs["first_report"]["path"],
            first_report_sha256=FIRST_SHA, diagnostic_path=inputs["diagnostic"]["path"],
            diagnostic_sha256=DIAGNOSTIC_SHA, inventory_sha256=INVENTORY_SHA, ledger_path=args.ledger,
            max_new_members=110554, max_new_bytes=962304377)
        report["inherited_first_report"] = dict(inputs["first_report"])
        report["original_run"] = copy.deepcopy(evidence.first_report["original_artifact"])
        native = modules["objects"]
        def native_check(value, label):
            counts["native_git"] += 1
            need(value, label)
        native.check = native_check
        objects = native.Objects(inputs["repo"], cached=inputs["source_cache"])
        run_gates(evidence, objects, identity, modules, report, check)
    except Exception as error:
        report["verification_errors"].append(dict(scope="supplement_outer", error=repr(error)))
        report["audit_verified"] = False
    finally:
        if evidence is not None:
            try:
                evidence.close()
            except Exception as error:
                report["verification_errors"].append(dict(scope="supplement_evidence_close", error=repr(error)))
            report["supplemental_reads"] = evidence.report()
        if objects is not None:
            report["source_digest_cache"] = dict(inherited=objects.cached_entries, newly_hashed=objects.new_entries,
                                                  retained=len(objects.digests), new_cache_written=False)
        report["checks"] = dict(counts, evidence=0 if evidence is None else evidence.checks,
                                **report.get("new_gate_checks", {}))
        report["total_new_checks"] = sum(report["checks"].values())
        invalidate_on_error(report)
        report["finished_at"] = dt.datetime.now(dt.timezone.utc).isoformat()
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open("x") as stream:
            json.dump(report, stream, sort_keys=True, indent=2, allow_nan=False)
            stream.write("\n")
    print(json.dumps({key: report.get(key) for key in ("audit_verified", "total_new_checks", "executed_outer_gates_count",
        "executed_observations_outer_gates_complete", "complete_hot_evidence", "all_frozen_hot_gates_passed", "verification_errors")}))
    return 0 if report["audit_verified"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
