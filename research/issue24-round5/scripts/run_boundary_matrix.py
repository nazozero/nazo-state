#!/usr/bin/env python3
"""One fixed-tree matrix on new topology families; no old campaign replay."""
import collections
import hashlib
import json
import os
from pathlib import Path
import random
import statistics
import subprocess
import time

from run_boundary_checks import ROOT, WORK, ENV, hashes

BINARY = WORK / "boundary/target/release/nazo-state-issue24-boundary"
VARIANTS = ["boundary-eager", "boundary-reference", "boundary-tree"]
CASES = [("grid", 0, 20, 30), ("grid", 128, 20, 30),
         ("subtree", 1, 20, 30), ("interval", 64, 20, 30),
         ("irregular", 50, 20, 30), ("grid", 0, 100, 0),
         ("subtree", 1, 20, 70)]
LATENCY_CASES = [CASES[1], CASES[2], CASES[4], CASES[5]]
SEEDS = [11, 23, 37, 51, 79]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def sources():
    result = hashes()
    result[str(Path(__file__).resolve().relative_to(ROOT))] = sha(Path(__file__))
    return result


def plan():
    result = []
    for mode, cases, seeds in [("throughput", CASES, SEEDS), ("latency", LATENCY_CASES, SEEDS[:3])]:
        for rep, seed in enumerate(seeds):
            shuffled = [(v, *case) for case in cases for v in VARIANTS]
            random.Random(0x24_B0A6 + seed + (mode == "latency")).shuffle(shuffled)
            for variant, family, parameter, point, churn in shuffled:
                result.append({"mode": mode, "variant": variant, "rows": 128, "columns": 128,
                               "family": family, "parameter": parameter, "point_percent": point, "churn_percent": churn,
                               "operations": 65536 if mode == "latency" else 16384,
                               "seed": seed, "repetition": rep})
    return result


def summarize(rows, destination):
    groups = collections.defaultdict(list)
    matched = collections.defaultdict(list)
    fields = ["mode", "variant", "rows", "columns", "family", "parameter", "point_percent", "churn_percent", "operations"]
    for row in rows:
        groups[tuple(row[k] for k in fields)].append(row)
        key = (row["mode"], row["rows"], row["columns"], row["family"], row["parameter"],
               row["point_percent"], row["churn_percent"], row["operations"], row["seed"])
        matched[key].append(row)
    for key, values in matched.items():
        assert len(values) == 3, key
        for field in ["checksum", "final_checksum", "initial_incidence_members", "max_incidence_members",
                      "final_incidence_members", "initial_boundary_members", "initial_max_boundary_degree",
                      "max_boundary_members", "max_boundary_degree", "final_boundary_members",
                      "final_max_boundary_degree", "set_requests", "insert_requests", "remove_requests",
                      "relabel_requests", "feedback_requests", "start_entries", "end_entries"]:
            assert len({v[field] for v in values}) == 1, (key, field)
    results = []
    for key, values in sorted(groups.items()):
        assert len(values) == (5 if key[0] == "throughput" else 3)
        result = dict(zip(fields, key))
        result["repetitions"] = len(values)
        measures = ["ns_per_unit", "setup_ns", "p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns",
                    "initial_incidence_members", "max_incidence_members", "final_incidence_members",
                    "initial_boundary_members", "initial_max_boundary_degree", "max_boundary_members",
                    "max_boundary_degree", "final_boundary_members", "final_max_boundary_degree",
                    "end_entries", "end_parity_members", "end_max_parity_degree"]
        for field in measures:
            data = ([v["elapsed_ns"] / v["operations"] for v in values] if field == "ns_per_unit"
                    else [v[field] for v in values if v[field] is not None])
            result[field] = ({"min": min(data), "median": statistics.median(data), "max": max(data), "all": data}
                             if data else None)
        results.append(result)
    assert len(rows) == 141 and len(groups) == 33 and len(matched) == 47
    report = {"rows": len(rows), "groups": len(groups), "matched_groups": len(matched),
              "throughput_rows": sum(v["mode"] == "throughput" for v in rows),
              "latency_rows": sum(v["mode"] == "latency" for v in rows),
              "latency_samples_aggregated": sum(v["sample_count"] for v in rows),
              "quantiles": "medians/ranges of per-run quantiles; not pooled quantiles", "summary": results}
    destination.write_text(json.dumps(report, indent=2) + "\n")


def main():
    output = WORK / "evidence/boundary-matrix.jsonl"
    provenance = WORK / "evidence/boundary-matrix.provenance.json"
    summary = WORK / "evidence/boundary-summary.json"
    assert not any(p.exists() for p in [output, provenance, summary]), "refusing to overwrite evidence"
    checks = json.loads((WORK / "evidence/boundary-checks.json").read_text())
    assert checks["passed"]
    for name, digest in checks["source_sha256"].items():
        assert sha(ROOT / name) == digest, name
    binary_before = sha(BINARY)
    assert binary_before == checks["release_files"][str(BINARY.relative_to(ROOT))]
    source_before = sources()
    old_affinity = sorted(os.sched_getaffinity(0))
    os.sched_setaffinity(0, {old_affinity[0]})
    selected = sorted(os.sched_getaffinity(0))
    assert selected == [old_affinity[0]]
    old_meta = json.loads((WORK / "evidence/matrix.provenance.json").read_text())
    executions = plan()
    assert len(executions) == 141
    meta = {"source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
            "executed_rust_source_commit": checks["source_commit"], "source_sha256": source_before,
            "binary_sha256_before": binary_before, "logical_affinity_before": old_affinity,
            "logical_affinity_during": selected, "physical_exclusivity": False,
            "earlier_probe_receipt": "evidence/matrix.provenance.json",
            "earlier_probe_receipt_sha256": sha(WORK / "evidence/matrix.provenance.json"),
            "earlier_pmu_probe": old_meta["pmu_probe"], "new_pmu_measurement": None,
            "compiler": subprocess.check_output(["rustc", "+1.100.0", "--version", "--verbose"], env=ENV, text=True),
            "plan": executions, "expected_rows": len(executions), "completed_rows": 0,
            "started_unix_ns": time.time_ns(), "evidence_class": "exploratory_shared_host"}
    provenance.write_text(json.dumps(meta, indent=2) + "\n")
    rows = []
    status = "incomplete"
    try:
        with output.open("x") as stream:
            for sequence, item in enumerate(executions):
                command = [str(BINARY), item["mode"], item["variant"], str(item["rows"]), str(item["columns"]),
                           item["family"], str(item["parameter"]), str(item["operations"]), str(item["point_percent"]),
                           str(item["churn_percent"]), str(item["seed"])]
                started = time.time_ns()
                run = subprocess.run(command, cwd=ROOT, env=ENV, capture_output=True, text=True, timeout=60)
                if run.returncode:
                    meta["failure"] = {"command": command, "exit_code": run.returncode,
                                       "stdout": run.stdout, "stderr": run.stderr}
                    raise RuntimeError("boundary measurement failed")
                row = json.loads(run.stdout)
                row["repetition"] = item["repetition"]
                row["sequence"] = sequence
                row["process_wall_ns"] = time.time_ns() - started
                for field, value in item.items():
                    assert row[field] == value, (field, row, item)
                assert row["sample_count"] == (row["operations"] if row["mode"] == "latency" else 0)
                assert sum(row[k] for k in ["set_requests", "insert_requests", "remove_requests", "relabel_requests", "feedback_requests"]) == row["operations"]
                for absent in ["btree_node_bytes", "allocator_calls", "cpu_cycles", "cache_misses"]:
                    assert row[absent] is None
                stream.write(json.dumps(row, separators=(",", ":")) + "\n")
                stream.flush()
                rows.append(row)
                meta["completed_rows"] = sequence + 1
                if (sequence + 1) % 16 == 0:
                    print(json.dumps({"completed_rows": sequence + 1, "total": len(executions)}), flush=True)
        summarize(rows, summary)
        status = "complete"
    except Exception as error:
        meta.setdefault("failure", {}).update({"exception": type(error).__name__, "message": str(error)})
        raise
    finally:
        meta["status"] = status
        meta["finished_unix_ns"] = time.time_ns()
        meta["source_unchanged"] = source_before == sources()
        meta["binary_sha256_after"] = sha(BINARY)
        meta["binary_unchanged"] = binary_before == meta["binary_sha256_after"]
        meta["logical_affinity_after"] = sorted(os.sched_getaffinity(0))
        meta["rows_sha256"] = sha(output) if output.exists() else None
        meta["summary_sha256"] = sha(summary) if summary.exists() else None
        provenance.write_text(json.dumps(meta, indent=2) + "\n")
        os.sched_setaffinity(0, old_affinity)
    assert meta["source_unchanged"] and meta["binary_unchanged"] and meta["logical_affinity_after"] == selected
    print(json.dumps({"completed_rows": len(rows), "matched_groups": len(rows) // 3}), flush=True)


if __name__ == "__main__":
    main()

