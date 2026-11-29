#!/usr/bin/env python3
"""Verify retained evidence and fixed-source bindings without rerunning timing."""
import collections
import csv
import hashlib
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]

def digest(raw):
    return hashlib.sha256(raw).hexdigest()

def frozen(commit, path):
    return subprocess.check_output(["git", "show", f"{commit}:{path}"], cwd=REPO)

def check(condition, message):
    if not condition:
        raise AssertionError(message)

def main():
    report = {"schema": 1, "kind": "retained_artifact_audit_not_a_benchmark",
              "script_sha256": digest(Path(__file__).read_bytes()), "main_matrices": {}}
    totals = collections.Counter()
    matrices = {}
    for name in ["c1-exploratory", "c2-targeted", "c3-layout"]:
        path = ROOT / "results" / (name + ".csv")
        p = json.loads((ROOT / "results" / (name + "-provenance.json")).read_text())
        check(digest(path.read_bytes()) == p["data_sha256"], name + " data digest")
        rows = list(csv.DictReader(path.open()))
        counts = dict(collections.Counter(r["pass"] for r in rows))
        check(counts == p["row_counts"], name + " row counts")
        check(p["integrity"]["source_and_binary_unchanged_during_matrix"], name + " integrity")
        check(p["source"]["source_changes"] == "", name + " dirty measured harness")
        check("release: 1.100.0\n" in p["source"]["rustc"], name + " compiler")
        for source, expected in p["source"]["sources"].items():
            check(digest(frozen(p["source"]["commit"], source)) == expected,
                  name + " source binding " + source)
        for state in p["pmu_states"].values():
            check(state["raw_counts"] is None, name + " unexpected PMU observation")
        check(all(r["evidence_class"] == "exploratory_unisolated" for r in rows), name + " class")
        for r in rows:
            r["work"] = json.loads(r["software_work"])
        matrices[name] = rows
        totals.update(counts)
        report["main_matrices"][name] = {
            "rows": len(rows), "passes": counts, "source_commit": p["source"]["commit"],
            "source_files_verified": len(p["source"]["sources"]),
            "binary_sha256": p["source"]["binary_sha256"], "data_sha256": p["data_sha256"],
            "formal_admission": p["environment"]["formal_admission"]}

    def paired(name, pairs, work_fields):
        rows = matrices[name]
        count = 0
        for left, right in pairs:
            def indexed(case):
                return {tuple(r[k] for k in ["pass", "n", "threads", "key_bytes", "payload_bytes", "seed", "operations"]): r
                        for r in rows if r["case"] == case}
            a, b = indexed(left), indexed(right)
            check(a.keys() == b.keys(), name + " pair domains")
            for key in a:
                check(a[key]["checksum"] == b[key]["checksum"], name + " paired checksum")
                for field in work_fields:
                    check(a[key]["work"][field] == b[key]["work"][field], name + " paired " + field)
                count += 1
        return count

    report["c2_equal_trace_pairs"] = paired("c2-targeted", [("group-gauge-line", "group-gauge-fused")],
        ["source_seqcst_stores", "source_atomic_store_bytes", "replayed_written_64b_line_support_sum"])
    report["c3_equal_geometry_trace_pairs"] = paired("c3-layout",
        [("orbit-update-line", "orbit-update-compiled"), ("orbit-inline-update-line", "orbit-inline-update-compiled")],
        ["first_cell_address_mod_64", "rust_cell_stride_bytes", "table_block_stride_bytes",
         "table_alignment_padding_bytes", "semantic_survivor_transfers", "semantic_survivor_representation_bytes",
         "semantic_inline_payload_bytes_transferred", "software_full_cell_write_line_envelopes", "dictionary_operations"])
    churn = [r for r in matrices["c2-targeted"] if r["case"] == "marked-churn"]
    for r in churn:
        w, ops = r["work"], int(r["operations"])
        check(w["semantic_survivor_transfers"] == 2 * ops, "churn transfer count")
        check(w["minimum_survivor_transfers_per_cycle"] == w["maximum_survivor_transfers_per_cycle"] == 2,
              "churn min/max")
        check(w["cycles_with_survivor_movement"] == ops, "churn movement cycles")
    report["c2_sustained_repair_rows"] = len(churn)
    for r in matrices["c3-layout"]:
        w = r["work"]
        check(w["first_cell_address_mod_64"] == 0, "C3 phase")
        check(w["records"] == 4 * w["blocks"] == ((int(r["n"]) + 3) // 4) * 4, "C3 record/block unit")
        check(w["dictionary_operations"] == 2 * int(r["operations"]), "C3 operation unit")
        if r["case"].endswith("compiled"):
            check(w["compiled_geometry_bound"] == 1 and w["compiled_controller_fallbacks"] == 0,
                  "C3 compiled binding")

    raw_path = ROOT / "results/supplemental-c3.jsonl"
    p = json.loads((ROOT / "results/supplemental-c3.provenance.json").read_text())
    check(digest(raw_path.read_bytes()) == p["output_sha256"], "supplemental digest")
    rows = [json.loads(line) for line in raw_path.read_text().splitlines()]
    check(len(rows) == 92, "supplemental count")
    for filename, expected in p["build"]["source_files_sha256"].items():
        path = "research/hardware-round4/supplemental/" + filename
        check(digest(frozen(p["source_checkpoint"], path)) == expected, "supplemental frozen source " + filename)
    check(p["source_binary_integrity_before_and_after"], "supplemental integrity")
    domains = collections.defaultdict(set)
    for row in rows:
        domains[(row["issue"], row["scale"], row["support_per_factor"], row["operations"])].add(row["checksum"])
        for field in ["cpu_cycles", "instructions", "cache_misses", "branch_misses", "coherence_events",
                      "hardware_atomic_operations", "actual_moved_bytes", "sample_p50_ns", "sample_p99_ns"]:
            check(row[field] is None, "supplemental unavailable field " + field)
        check(row["sample_count"] == 0, "supplemental samples")
        if row["pass"] == "allocation_census":
            check(row["elapsed_ns"] is None, "census timing")
        totals["census" if row["pass"] == "allocation_census" else "throughput"] += 1
    check(all(len(v) == 1 for v in domains.values()), "supplemental semantic digest")
    report["supplemental"] = {"rows": len(rows), "same_semantic_domains": len(domains),
                              "source_commit": p["source_checkpoint"], "data_sha256": p["output_sha256"],
                              "binary_sha256": p["build"]["binary_sha256"]}
    report["totals"] = dict(totals)
    report["total_rows"] = sum(totals.values())
    check(report["total_rows"] == 952, "whole-round row count")
    report["limitations"] = ["No new timing, proof search or physical-host admission is performed.",
                             "Source/data integrity does not certify all historical machine code or hardware causation.",
                             "C1 actual-binary review remains unavailable as documented; C2 scoped machine-code receipt is separate."]
    (ROOT / "evidence/final-artifact-audit.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))

if __name__ == "__main__":
    main()
