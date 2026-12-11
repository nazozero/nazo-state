"""Bind new outer proofs to immutable first-pass Hot24 numerical conclusions.

No histogram, CPU delta, rate, ratio, median, threshold or adverse classification
is recomputed. The returned full view is for the frozen schedule reader in RAM;
persist the small receipt beside a reference to the first report, not a second
copy of its numerical payload. An absent AB stage remains absent/unknown.
"""
import copy
import re

from hot_evidence_v1 import need, relative

HEX = re.compile(r"[0-9a-f]{64}\Z")
PROCESS_PATHS = {
    "commands": {"embedded": "measurement"},
    "native": {"embedded": "measurement"},
    "tcp": {"service": "server-initial", "client": "measurement"},
    "tcp-two-nodes": {"coordinator": "coordinator-initial", "peer": "peer-initial", "client": "measurement"},
}


def process_proofs(row, cell, ref):
    """Every timed role needs a newly validated actual completion association."""
    paths = PROCESS_PATHS[cell["surface"]]
    actual = ref.get("verified_process_elfs")
    if not isinstance(actual, dict) or set(actual) != set(paths):
        return None, "missing_complete_actual_process_ELF_roster"
    for role, suffix in paths.items():
        proof = actual[role]
        if not isinstance(proof, dict) or proof.get("verified") is not True:
            return None, "actual_process_ELF_proof_not_verified:" + role
        before = row.get("before", {}).get("processes", {}).get(role, {})
        after = row.get("after", {}).get("processes", {}).get(role, {})
        directory = row["directory"] + "/" + suffix
        expected = dict(process_directory=directory, completion_member=directory + "/completion.json")
        need(all(proof.get(key) == value for key, value in expected.items()), "actual process receipt belongs to exact observation role")
        need(proof.get("pid") == before.get("pid") == after.get("pid")
             and type(proof.get("pid")) is int and proof["pid"] > 0,
             "actual process proof matches both original measured PID phases")
        need(isinstance(proof.get("sha256"), str) and HEX.fullmatch(proof["sha256"]) is not None
             and all(proof["sha256"] == phase.get("executable", {}).get("prehashed_sha256") for phase in (before, after)),
             "actual complete ELF identity matches both inherited process samples")
        need(type(proof.get("bytes")) is int and proof["bytes"] > 0
             and all(proof["bytes"] == phase.get("executable", {}).get("actual_stat", {}).get("size") for phase in (before, after)),
             "actual complete ELF size matches both inherited process samples")
        need(isinstance(proof.get("completion_sha256"), str)
             and HEX.fullmatch(proof["completion_sha256"]) is not None,
             "actual exact completion member has its original inventory identity")
    return copy.deepcopy(actual), None


def numeric_projection(value):
    """Remove only the explicitly allowed outer-proof fields for an equality guard."""
    value = copy.deepcopy(value)
    value.pop("unresolved_cells", None)
    for cell in value["cells"]:
        for key in ("outer_aa_gate", "status"):
            cell["aa_to_ab"].pop(key, None)
        for stage in cell["stages"].values():
            for row in stage["observations"]:
                for key in ("independent_functional_gate", "source_gate", "elf_identity"):
                    row.pop(key, None)
            computed = stage["recomputed"]
            computed.pop("outer_gates", None)
            computed.pop("independent_complete", None)
            for pair in computed["same_elf_control_receipts"]:
                pair.pop("outer_identity_verified", None)
    return value


def gate_overlay(first_metrics, refs, *, source_complete):
    need(type(source_complete) is bool, "explicit global source completion, never a truthy object")
    need(first_metrics["no_arithmetic_verification_errors"] is True
         and first_metrics["verification_error_count"] == 0 and not first_metrics["errors"],
         "only independently closed first arithmetic may be inherited")
    need(len(first_metrics["cells"]) == 24 and first_metrics["counts"]["declared_observation_slots"] == 576,
         "original full frozen Hot24 roster")
    result = copy.deepcopy(first_metrics)
    observation_patches, stage_patches = [], []
    all_dirs, supplied = set(), set(refs)
    actual_proofs = {}
    for cell in result["cells"]:
        for phase in ("aa", "ab"):
            stage = cell["stages"][phase]
            for row in stage["observations"]:
                directory = relative(row["directory"])
                need(directory not in all_dirs, "unique original observation gate directory")
                all_dirs.add(directory)
                ref = refs.get(directory, {})
                need(isinstance(ref, dict), "explicit independent observation reference")
                functional, source = ref.get("independent_functional_gate"), ref.get("source_gate")
                need(functional in (None, False, True) and (functional is None or type(functional) is bool)
                     and source in (None, False, True) and (source is None or type(source) is bool),
                     "outer gates are exact true/false/unknown")
                need(source is not True or source_complete, "unfinished global source proof cannot promote an observation")
                if not row["present"]:
                    need(functional is not True and source is not True,
                         "unexecuted observation cannot receive a successful proof")
                    functional = source = None
                if "source_arm" in ref:
                    need(ref["source_arm"] == row["actual_arm"], "new outer gate retains original actual arm")
                proof, unknown = None, None
                if row["present"] and source is True:
                    proof, unknown = process_proofs(row, cell["cell"], ref)
                    if proof is None:
                        source = None
                row["independent_functional_gate"], row["source_gate"] = functional, source
                row["elf_identity"] = copy.deepcopy(ref.get("elf_identity")) if source is True else None
                if proof is not None:
                    actual_proofs[directory] = proof
                if row["present"] or ref:
                    observation_patches.append(dict(directory=directory, independent_functional_gate=functional,
                        source_gate=source, elf_identity=row["elf_identity"], actual_process_elfs=proof,
                        unknown=unknown, original_numeric_evidence="inherited unchanged from first report"))
            computed = stage["recomputed"]
            gates = [row[key] for row in stage["observations"]
                     for key in ("independent_functional_gate", "source_gate")]
            outer = False if any(value is False for value in gates) else True if len(gates) == 24 and all(value is True for value in gates) else None
            computed["outer_gates"] = outer
            computed["independent_complete"] = bool(computed["sampling_complete"] and computed["observation_files_complete"]
                                                     and not any(computed["unknown"].values()) and outer is True)
            by_pair = {}
            for row in stage["observations"]:
                by_pair.setdefault(row["pair"], []).append(row)
            for pair in computed["same_elf_control_receipts"]:
                members = by_pair.get(pair["pair"], [])
                pair["outer_identity_verified"] = (len(members) == 2
                    and all(row["source_gate"] is True and row["directory"] in actual_proofs for row in members))
            stage_patches.append(dict(cell=cell["index"], phase=phase, present=stage["present"],
                outer_gates=outer, independent_complete=computed["independent_complete"],
                same_elf_outer_verified=[x["outer_identity_verified"] for x in computed["same_elf_control_receipts"]]))
        numeric = cell["stages"]["aa"]["recomputed"]
        decision = cell["aa_to_ab"]
        decision["outer_aa_gate"] = numeric["outer_gates"]
        decision["status"] = ("ab_numerically_required_outer_gate_pending" if numeric["numeric_aa_stable"] and numeric["outer_gates"] is not True else
                              "ab_required" if numeric["numeric_aa_stable"] else "own_aa_skip_observed" if decision["skip_record_present"] else
                              "unresolved_aa_or_uncompleted_schedule")
        need(decision["execution_authorized_by_metrics"] is False, "metric overlay cannot authorize execution")
    need(supplied <= all_dirs, "new proof references contain no undeclared observation")
    result["unresolved_cells"] = [dict(cell=cell["index"], phase=phase, reason=stage["recomputed"]["conclusion"])
                                  for cell in result["cells"] for phase, stage in cell["stages"].items()
                                  if not stage["recomputed"]["independent_complete"]]
    need(numeric_projection(result) == numeric_projection(first_metrics), "every closed first numerical field remains exactly unchanged")
    need(result["adopt"] is False and result["product_accepted"] is False,
         "supplement does not adopt the candidate")
    receipt = dict(schema="session-g.ts-hot.gate-only-overlay.v1", numerical_recomputation=False,
                   histogram_reread=False, source_complete=source_complete,
                   original_counts=copy.deepcopy(first_metrics["counts"]),
                   observation_gate_patches=observation_patches, stage_gate_patches=stage_patches,
                   preserved_negative_cells=copy.deepcopy(first_metrics["negative_cells"]),
                   unresolved_cells=copy.deepcopy(result["unresolved_cells"]),
                   absent_AB_stages=[cell["index"] for cell in result["cells"] if not cell["stages"]["ab"]["present"]],
                   same_ELF_scope="only every actual timed process role bound; no ratio or adverse result is waived",
                   scope="inherited first numbers plus newly verified outer proof gates; absent remains unknown",
                   adopt=False, execution_authorized_by_metrics=False)
    return dict(metrics_for_schedule=result, receipt=receipt)
