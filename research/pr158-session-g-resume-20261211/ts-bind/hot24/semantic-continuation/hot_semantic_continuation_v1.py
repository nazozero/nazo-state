#!/usr/bin/env python3
"""Finish only the outstanding Hot24 semantics and original global schedule.

Both previous audit attempts remain immutable. Product, numerical, completed
source/ELF/command-member/KV-semantic gates are never rerun here.
"""
import argparse
import copy
import datetime as dt
import importlib.util
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
from hot_evidence_v1 import decode_json, file_identity, need, sha

FIRST_SHA = "83057878b5571f0c94e8951830d6358f3f4386f6badfc4029eba1a3952c3dbf8"
PRIOR_SHA = "e4444c33a8b65b346f2815482980ae6705e2f472a8dbaebd8dc94ab830b4479a"
PRIOR_LEDGER_SHA = "328728e855e533e8681c948124c95409e90129700d183a6c1143dad2dc4eee06"
ORACLE_DIAGNOSTIC_SHA = "a139d0dff2e349e9f64cd57db3b04f69e69f84347eaabc6da7dc8b025303336d"
CONTRACT_SHA = "f4295bb1dfc0665bbbe9d33c5c9f2d68fddea5fe34b09ebda70010aa5d7265c6"
INVENTORY_SHA = "ce951625d0b2037b992caeb604b1816c4b69e640d305946a557e8e6164ce3b04"
SOURCE_DIAGNOSTIC_SHA = "3b5af71bc8976f023b45db79446bc5d3c5c9d73836e47ab31f089d7999dd40d9"


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def pinned_json(item):
    raw = Path(item["path"]).read_bytes()
    need(sha(raw) == item["sha256"], "exact continuation metadata: " + item["path"])
    return decode_json(raw)


def load(item, name):
    need(file_identity(item["path"])["sha256"] == item["sha256"], "exact continuation module: " + name)
    spec = importlib.util.spec_from_file_location(name, item["path"])
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def restore_context(e, contract, modules, report, check, metadata_check, context):
    first, prior = e.first_report, e.prior_supplement
    check(prior["inherited_first_report"]["sha256"] == FIRST_SHA
          and prior["source"]["complete"] is True and prior["source"]["unknown"] == [],
          "closed source proof belongs to the exact immutable first audit")
    check(prior["inherited_command_bindings"]["commands"] == 1736
          and prior["inherited_command_bindings"]["bound_member_references"] == 3472,
          "all original command member identities were already proved")
    check(prior["source_digest_cache"] == dict(inherited=2751, new_cache_written=False,
                                               newly_hashed=0, retained=2751),
          "completed source proof used the already closed digest cache")
    check(prior["verification_errors"] == [
        dict(failures=253, scope="new_functional"),
        dict(error="ValueError('AB is supported by its own independently complete functional/source/AA gate')",
             scope="new_global_schedule")], "only the known unfinished semantic/global scopes are resumed")
    commands = first["commands"]
    check(len(commands["original_commands"]) == commands["started_count"]
          == commands["completed_count"] == 1736 and commands["failures"] == [],
          "exact closed command union is inherited without member rebinding")
    original_numeric_sha = sha(canonical(first["metrics"]))
    check(original_numeric_sha == prior["inherited_numeric_canonical_sha256"],
          "same original numerical report is inherited through both prior attempts")
    source = modules["source"].Sources(e, None, first["identity"])
    context["source"] = source
    source.cfg = contract
    source.report = copy.deepcopy(prior["source"])
    source.study_root = source.report["study_root"]
    source.output_root = source.report["output_root"]
    source.work = source.report["work_root"]
    source.helpers = copy.deepcopy(source.report["inherited_helpers"])
    source.commands, source_receipt = modules["restore"].restore_source_commands(source.report, commands, metadata_check)
    report["source_command_restoration"] = source_receipt
    report["inherited_source"] = copy.deepcopy(prior["source"])
    report["inherited_source_scope"] = "exact closed source/8 aliases/7 actual ELF bodies; no Source.run/build/finish or body/magic/source rehash"
    restored = modules["restore"].restore_kv_metadata(prior, first["metrics"], contract["measurement"],
                                                       commands, e.body, metadata_check)
    functional = modules["functional"].Functional(e, source.report, contract)
    context["functional"] = functional
    functional.processes.update(restored["processes"])
    context["inherited_KV_process_keys"] = set(restored["processes"])
    report["KV_metadata_restoration"] = restored["receipt"]
    report["functional"] = dict(oracle=None, native_control_audits=[], observations=restored["observations"],
        inherited_KV_semantic_observations=288, new_TS_attempted=0, new_TS_complete=0,
        deferred_TS_observations=0, untimed_gate=False, errors=functional.errors,
        scope="producer already ran controls; only remaining independent functional audits run now")
    report["prior_failures"] = dict(original=copy.deepcopy(first["verification_errors"]),
                                      first_supplement=copy.deepcopy(prior["verification_errors"]))
    report["preserved_original_counts"] = copy.deepcopy(first["metrics"]["counts"])
    report["preserved_negative_cells"] = copy.deepcopy(first["metrics"]["negative_cells"])
    report["inherited_numeric_canonical_sha256"] = original_numeric_sha
    return source, functional, restored["references"], commands, original_numeric_sha


def remaining_untimed(e, source, functional, report, check):
    result = report["functional"]
    e.phase = "remaining/oracle"
    try:
        result["oracle"] = functional.oracle_control()
    except Exception as error:
        functional.errors.append(dict(directory="untimed/oracle", error=repr(error)))
    original_rows = []
    for arm in ("baseline", "candidate"):
        for i, cell in enumerate(source.cfg["measurement"]["native_control"]["functional_cases"]):
            folder = f"untimed/native-{arm}-{i}"
            e.phase = "remaining/" + folder
            try:
                value = functional.kv(folder, cell, arm, cell["ms"], untimed=True)
                result["native_control_audits"].append(dict(directory=folder, complete=True, **value))
                original_rows.append(e.json(folder + "/result.json"))
            except Exception as error:
                functional.errors.append(dict(directory=folder, error=repr(error)))
                result["native_control_audits"].append(dict(directory=folder, complete=False, unknown=repr(error)))
    if result["oracle"] is not None and len(original_rows) == 4:
        try:
            untimed = e.json("untimed/result.json")
            ids = {arm: source.report["aliases"][arm + "/native-driver"]["sha256"]
                   for arm in ("baseline", "candidate")}
            check(untimed["complete"] is True and untimed["not_performance"] is True
                  and untimed["native_controls"] == original_rows and untimed["actual_native_elf_sha256"] == ids
                  and untimed["identity_equal"] is (len(set(ids.values())) == 1),
                  "all original four Native controls and standalone oracle have completed independent audits")
            result["untimed_gate"] = True
        except Exception as error:
            functional.errors.append(dict(directory="untimed", error=repr(error)))


def remaining_TS(e, source, functional, refs, report, common, check):
    result, plan, expected = report["functional"], source.cfg["measurement"], 0
    for i, phase, pair, position, role, folder, arm in common.present_roster(e.first_report["metrics"], plan, check):
        if plan["cells_in_order"][i]["facet"] == "idle-kv":
            check(folder in refs, "completed KV scope is restored, never executed again")
            continue
        expected += 1
        check(folder not in refs, "remaining TS scope was not inherited as completed")
        ref = dict(source_arm=arm, independent_functional_gate=None, source_gate=None)
        refs[folder] = ref
        if functional.oracle is None:
            result["observations"].append(dict(directory=folder, complete=False,
                unknown="required standalone oracle audit remains incomplete; no original TS body reread"))
            result["deferred_TS_observations"] += 1
            continue
        e.phase = "remaining/" + folder
        result["new_TS_attempted"] += 1
        try:
            row = e.json(folder + "/result.json")
            check(row["pair"] == pair and row["position"] == position and row["role"] == role
                  and row["phase"] == phase and row["actual_source"] == source.cfg["products"][arm]["sha"],
                  "exact still-unfinished TS observation role/source")
            value = functional.ts(folder, plan["cells_in_order"][i], arm, plan[phase + "_ms"])
            binary = value.pop("binary")
            ref.update(independent_functional_gate=True, source_gate=True,
                elf_identity={k: binary[k] for k in ("source_arm", "role", "sha256", "bytes")},
                verified_process_elfs=common.actual_process_refs(functional, e, folder, plan["cells_in_order"][i]))
            result["observations"].append(dict(directory=folder, complete=True, **value))
            result["new_TS_complete"] += 1
        except Exception as error:
            functional.errors.append(dict(directory=folder, error=repr(error)))
            ref.update(independent_functional_gate=False, source_gate=False)
            result["observations"].append(dict(directory=folder, complete=False, unknown=repr(error)))
        if result["new_TS_attempted"] % 24 == 0:
            print(json.dumps({"stage": "remaining_TS_audit", "attempted": result["new_TS_attempted"],
                              "complete": result["new_TS_complete"], "errors": len(functional.errors)}), flush=True)
    check(expected == 252 and len(refs) == 540, "exact remaining 252 TS observations plus 288 inherited KV")
    result["observed_complete"] = sum(x.get("complete") is True for x in result["observations"])
    if result["deferred_TS_observations"]:
        functional.errors.append(dict(scope="remaining_TS", deferred=result["deferred_TS_observations"],
                                      error="standalone oracle prerequisite is incomplete"))


def recovery_index(context, evidence, report):
    """Persist compact membership references even after a later gate failure."""
    source, functional = context.get("source"), context.get("functional")
    result = dict(original_command_dictionaries_sha256=FIRST_SHA,
                  inherited_completed_scope_report_sha256=PRIOR_SHA,
                  source_command_keys=[] if source is None else sorted(source.commands),
                  functional_processes={})
    if functional is not None:
        completed = {x["directory"] for x in report["functional"]["observations"] if x.get("complete") is True}
        completed.update(x["directory"] for x in report["functional"]["native_control_audits"] if x.get("complete") is True)
        if report["functional"]["oracle"] is not None:
            completed.add("untimed/oracle")
        old = context.get("inherited_KV_process_keys", set())
        for folder, process in functional.processes.items():
            member = folder + "/completion.json"
            original = evidence.body(member)
            binary = process.get("binary")
            result["functional_processes"][folder] = dict(
                completion_member=member, completion_sha256=original["sha256"], pid=process.get("pid"),
                source_alias=None if binary is None else binary["source_arm"] + "/" + binary["role"],
                started_at=process.get("started_at"), ended_at=process.get("ended_at"),
                scope="inherited_KV" if folder in old else "remaining_functional",
                containing_functional_scope_complete=any(folder.startswith(x + "/") for x in completed))
    report["recovery_index"] = result


def run(e, contract, modules, report, check, metadata_check, context):
    source, functional, refs, commands, numeric_sha = restore_context(e, contract, modules, report, check, metadata_check, context)
    remaining_untimed(e, source, functional, report, check)
    remaining_TS(e, source, functional, refs, report, modules["common"], check)
    if functional.errors:
        report["verification_errors"].append(dict(scope="remaining_functional", failures=len(functional.errors)))
    overlay = modules["overlay"].gate_overlay(e.first_report["metrics"], refs, source_complete=True)
    report["gate_overlay"] = overlay["receipt"]
    stage_proofs = modules["common"].present_stage_proofs(e.first_report["metrics"], overlay["receipt"], check)
    report["executed_stage_proofs"] = stage_proofs
    check(sha(canonical(e.first_report["metrics"])) == numeric_sha,
          "all original numbers/ratios/medians/negative and absent slots remain unchanged")
    try:
        e.phase = "remaining/global-schedule"
        report["schedule"] = modules["outer"].schedule(e, source, functional, overlay["metrics_for_schedule"],
            commands, e.first_report["original_terminal_state"], check)
    except Exception as error:
        report["verification_errors"].append(dict(scope="remaining_global_schedule", error=repr(error)))
    check(not e.report().get("member_failures"), "no new selected-member failure may be ignored")
    report["new_gate_checks"] = dict(functional=functional.checks, global_fetch_metadata=source.checks)
    report["unresolved_cells"] = copy.deepcopy(overlay["receipt"]["unresolved_cells"])
    complete = (not report["verification_errors"] and report["functional"]["untimed_gate"]
                and report["functional"]["observed_complete"] == 540
                and stage_proofs["complete"] and "schedule" in report)
    report["executed_observations_outer_gates_complete"] = complete
    report["executed_outer_gates_count"] = report["functional"]["observed_complete"]
    report["eligible_adverse_cells"] = ([row for row in report["preserved_negative_cells"]
        if row["phase"] == "ab" and overlay["metrics_for_schedule"]["cells"][row["cell"]]["stages"]["ab"]["recomputed"]["independent_complete"]]
        if complete else [])
    report["complete_hot_evidence"] = complete and not report["unresolved_cells"]
    report["all_frozen_hot_gates_passed"] = report["complete_hot_evidence"] and not report["preserved_negative_cells"]
    report["audit_verified"] = not report["verification_errors"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--freeze", type=Path, required=True)
    parser.add_argument("--freeze-sha256", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--ledger", type=Path, required=True)
    args = parser.parse_args()
    need(not args.output.exists() and not args.ledger.exists() and args.output.resolve() != args.ledger.resolve(),
         "fresh distinct first semantic-continuation output and ledger")
    report = dict(schema="session-g.ts-hot.semantic-continuation.v1", started_at=dt.datetime.now(dt.timezone.utc).isoformat(),
        frozen_contract={"path": str(args.freeze), "sha256": args.freeze_sha256}, verification_errors=[],
        audit_verified=False, complete_hot_evidence=False, all_frozen_hot_gates_passed=False,
        executed_observations_outer_gates_complete=False, eligible_adverse_cells=[],
        product_executed=False, metrics_recomputed=False, completed_KV_semantics_rerun=False,
        completed_Source_gates_rerun=False, full_ELF_rehashed=False, command_member_bindings_rerun=False,
        original_attempts_overwritten=False, adopt=False, cold_authorized=False,
        decision="HOLD; this audit grants no product adoption or further performance experiment")
    e, modules, context = None, {}, {}
    counts = dict(coordinator=0, restored_metadata=0)
    def check(value, label):
        counts["coordinator"] += 1
        need(value, label)
    def metadata_check(value, label):
        counts["restored_metadata"] += 1
        need(value, label)
    try:
        freeze = pinned_json({"path": str(args.freeze), "sha256": args.freeze_sha256})
        check(freeze["ready_for_actual_semantic_continuation"] is True, "independent continuation review and freeze must close")
        check(file_identity(Path(__file__))["sha256"] == freeze["modules"]["coordinator"]["sha256"],
              "exact separately frozen semantic coordinator")
        for name, item in freeze["modules"].items():
            if name != "coordinator":
                modules[name] = load(item, "hot_semantic_" + name)
        inputs = freeze["inputs"]
        for key, expected in (("first_report", FIRST_SHA), ("prior_supplement", PRIOR_SHA),
                              ("prior_ledger", PRIOR_LEDGER_SHA), ("oracle_diagnostic", ORACLE_DIAGNOSTIC_SHA),
                              ("source_diagnostic", SOURCE_DIAGNOSTIC_SHA), ("contract", CONTRACT_SHA)):
            check(inputs[key]["sha256"] == expected, "exact inherited continuation input: " + key)
        contract = pinned_json(inputs["contract"])
        e = modules["evidence"].SemanticContinuationEvidence(
            first_report_path=inputs["first_report"]["path"], first_report_sha256=FIRST_SHA,
            diagnostic_path=inputs["source_diagnostic"]["path"], diagnostic_sha256=SOURCE_DIAGNOSTIC_SHA,
            inventory_sha256=INVENTORY_SHA, ledger_path=args.ledger,
            prior_supplement_path=inputs["prior_supplement"]["path"], prior_supplement_sha256=PRIOR_SHA,
            prior_ledger_path=inputs["prior_ledger"]["path"], prior_ledger_sha256=PRIOR_LEDGER_SHA,
            oracle_diagnostic_path=inputs["oracle_diagnostic"]["path"], oracle_diagnostic_sha256=ORACLE_DIAGNOSTIC_SHA,
            max_new_members=110554, max_new_bytes=962304377)
        report["inherited_inputs"] = copy.deepcopy(inputs)
        report["original_run"] = copy.deepcopy(e.first_report["original_artifact"])
        run(e, contract, modules, report, check, metadata_check, context)
    except Exception as error:
        report["verification_errors"].append(dict(scope="semantic_continuation", error=repr(error)))
    finally:
        if e is not None:
            try:
                recovery_index(context, e, report)
            except Exception as error:
                report["verification_errors"].append(dict(scope="compact_recovery_index", error=repr(error)))
            try:
                e.close()
            except Exception as error:
                report["verification_errors"].append(dict(scope="semantic_evidence_close", error=repr(error)))
            report["continuation_reads"] = e.report()
        if context.get("functional") is not None:
            report["new_gate_checks"] = dict(functional=context["functional"].checks,
                                             global_fetch_metadata=context["source"].checks)
        report["checks"] = dict(counts, evidence=0 if e is None else e.checks, **report.get("new_gate_checks", {}))
        report["total_new_checks"] = sum(report["checks"].values())
        if report["verification_errors"]:
            report.update(audit_verified=False, complete_hot_evidence=False, all_frozen_hot_gates_passed=False,
                          executed_observations_outer_gates_complete=False, eligible_adverse_cells=[])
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
