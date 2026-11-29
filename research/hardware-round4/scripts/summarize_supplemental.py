#!/usr/bin/env python3
"""Summarize retained supplemental rows; never run a benchmark or drop outliers."""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import statistics

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("input", type=Path)
parser.add_argument("output", type=Path)
args = parser.parse_args()
raw = args.input.read_bytes()
rows = [json.loads(line) for line in raw.splitlines()]
provenance = json.loads(args.input.with_suffix(".provenance.json").read_text())
assert hashlib.sha256(raw).hexdigest() == provenance["output_sha256"]
assert provenance["source_binary_integrity_before_and_after"]
assert provenance["all_cross_representation_checksums_equal"]
groups = defaultdict(list)
census = {}
semantic_digests = defaultdict(set)
null_fields = ("sample_p50_ns", "sample_p99_ns", "cpu_cycles", "instructions",
               "cache_misses", "branch_misses", "hardware_atomic_operations",
               "coherence_events", "actual_moved_bytes")
for row in rows:
    assert row["source_checkpoint"] == provenance["source_checkpoint"]
    assert row["binary_sha256"] == provenance["build"]["binary_sha256"]
    assert all(row[field] is None for field in null_fields)
    assert row["sample_count"] == 0 and row["sample_every"] is None
    key = (row["issue"], row["scale"], row["support_per_factor"], row["case"])
    semantic_digests[(row["issue"], row["scale"], row["support_per_factor"], row["operations"])].add(row["checksum"])
    if row["pass"] == "timing":
        assert row["allocator_calls"] is None
        groups[key].append(row)
    else:
        assert row["pass"] == "allocation_census" and row["elapsed_ns"] is None
        assert key not in census
        census[key] = row
assert all(len(values) == 1 for values in semantic_digests.values())
assert len(rows) == provenance["rows"]
assert provenance["logical_affinity_applied"] == provenance["logical_affinity_after"] == [provenance["logical_cpu_requested"]]
summary = []
for key, group in sorted(groups.items()):
    assert len(group) == provenance["repetitions"]
    ns = [row["elapsed_ns"] / row["operations"] for row in group]
    count = census[key]
    summary.append({
        "issue": key[0], "scale": key[1], "support": key[2], "case": key[3],
        "operations_per_trace": group[0]["operations"], "repetitions": len(group),
        "ns_per_operation": {"median": statistics.median(ns), "min": min(ns), "max": max(ns),
                             "all": ns, "max_over_min": max(ns) / min(ns)},
        "median_operations_per_second": statistics.median([1e9 / value for value in ns]),
        "allocator_calls": count["allocator_calls"],
        "reallocation_calls": count["reallocation_calls"],
        "allocator_calls_per_operation": count["allocator_calls"] / count["operations"],
        "allocator_requested_bytes": count["allocator_requested_bytes"],
        "requested_bytes_per_operation": count["allocator_requested_bytes"] / count["operations"],
        "deallocator_calls": count["deallocator_calls"],
        "retained_vector_capacity_bytes": count["retained_vector_capacity_bytes"],
        "event_records": count["event_records"], "color_index_records": count["color_index_records"],
        "snapshot_records": count["snapshot_records"], "checksum": count["checksum"],
    })
assert set(groups) == set(census)
result = {
    "schema": 1, "raw_sha256": hashlib.sha256(raw).hexdigest(),
    "source_checkpoint": provenance["source_checkpoint"],
    "binary_sha256": provenance["build"]["binary_sha256"],
    "source_binary_integrity_before_and_after": True,
    "logical_affinity_applied": provenance["logical_affinity_applied"],
    "logical_affinity_after": provenance["logical_affinity_after"],
    "all_semantic_digests_equal": True,
    "all_unavailable_hardware_and_latency_metrics_null": True,
    "method": "per-row elapsed_ns/operations, median/min/max across all three runs, no outlier exclusion",
    "evidence_class": "exploratory_shared_host", "formal_hardware_gate": "blocked",
    "timing_rows": sum(map(len, groups.values())), "allocation_census_rows": len(census),
    "groups": summary,
}
args.output.write_text(json.dumps(result, indent=2) + "\n")
print("| Issue | Case | Scale | Support | Median ns/op | Full range ns/op | Alloc calls/op | Retained vector bytes |")
print("|---|---|---:|---:|---:|---:|---:|---:|")
for row in summary:
    ns = row["ns_per_operation"]
    print(f"| #{row['issue']} | {row['case']} | {row['scale']} | {row['support'] if row['support'] is not None else '—'} | {ns['median']:.3f} | {ns['min']:.3f}–{ns['max']:.3f} | {row['allocator_calls_per_operation']:.4f} | {row['retained_vector_capacity_bytes'] if row['retained_vector_capacity_bytes'] is not None else 'null'} |")
