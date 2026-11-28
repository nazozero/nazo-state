#!/usr/bin/env python3
"""Export every repetition as CSV, or explicit per-configuration median JSON."""
import argparse
import collections
import csv
import json
import statistics
import sys

parser = argparse.ArgumentParser()
parser.add_argument("files", nargs="+")
parser.add_argument("--medians", action="store_true")
args = parser.parse_args()
rows = []
for file in args.files:
    with open(file, encoding="utf-8") as source:
        rows.extend(json.loads(line) for line in source)

if args.medians:
    groups = collections.defaultdict(list)
    for row in rows:
        # Do not pool different datasets, settings, builds, or measurement modes.
        identity = [row["config"], row["source_revision"], row["source_dirty"],
                    row["rustc"], row["valkey_version"], row["storage_comparison"],
                    row.get("harness_version", 1)]
        groups[json.dumps(identity, sort_keys=True)].append(row)
    summary = []
    for group in groups.values():
        first = group[0]
        c = first["config"]
        measurements = [row["measurement"] for row in group]
        def median(field):
            values = [m[field] for m in measurements]
            return None if any(v is None for v in values) else statistics.median(values)
        throughput = [m["successful_operations_per_second"] for m in measurements]
        item = {field: c[field] for field in ["engine", "workload", "threads", "shards", "io_threads", "pipeline"]}
        item.update({
            "config": c,
            "source_revision": first["source_revision"],
            "source_dirty": first["source_dirty"],
            "harness_version": first.get("harness_version", 1),
            "comparative_status": "superseded_seed_offset" if first.get("harness_version", 1) == 1 else "current",
            "repetitions": len(group),
            "median_operations_per_second": statistics.median(throughput),
            "min_operations_per_second": min(throughput),
            "max_operations_per_second": max(throughput),
            "median_p95_ns": statistics.median(m["latency"]["p95_ns"] for m in measurements),
            "median_p99_ns": statistics.median(m["latency"]["p99_ns"] for m in measurements),
            "median_p999_ns": statistics.median(m["latency"]["p999_ns"] for m in measurements),
            "median_cpu_cores": median("total_mean_cpu_cores"),
            "median_peak_rss_kib": median("sampled_total_peak_rss_kib"),
            "median_peak_pss_kib": median("sampled_total_peak_pss_kib"),
            "errors": sum(m["errors"] for m in measurements),
            "invariants_pass": all(m["invariant_ok"] for m in measurements),
            "latency_kind": measurements[0]["latency_kind"],
            "storage_comparison": first["storage_comparison"],
        })
        summary.append(item)
    json.dump({"raw_files": args.files,
               "statistic": "median of per-repetition metrics, not a merged latency distribution",
               "warning": "Version 1 performance comparisons are superseded; see results/SUPERSEDED.md" if any(r.get("harness_version", 1) == 1 for r in rows) else None,
               "groups": summary}, sys.stdout, indent=2)
    print()
else:
    writer = csv.writer(sys.stdout)
    writer.writerow(["harness_version", "comparative_status", "engine", "mode", "workload", "threads", "shards", "distribution", "io_threads", "pipeline", "repetition", "ops_s", "claimed_s", "rejected_s", "latency_kind", "p95_us", "p99_us", "p999_us", "samples", "errors", "cpu_cores_total", "rss_peak_kib_total", "pss_peak_kib_total", "target_rate", "unissued_arrivals", "invariant_ok", "storage_comparison"])
    for row in rows:
        c, m = row["config"], row["measurement"]
        latency = m["latency"]
        writer.writerow([row.get("harness_version", 1), "superseded_seed_offset" if row.get("harness_version", 1) == 1 else "current", c["engine"], c["mode"], c["workload"], c["threads"], c["shards"], "hot" if c["hot"] else "uniform", c["io_threads"], c["pipeline"], row["repetition"], m["successful_operations_per_second"], m["claimed_per_second"], m["rejected_per_second"], m["latency_kind"], latency["p95_ns"]/1000, latency["p99_ns"]/1000, latency["p999_ns"]/1000, latency["samples"], m["errors"], m["total_mean_cpu_cores"], m["sampled_total_peak_rss_kib"], m["sampled_total_peak_pss_kib"], c["target_rate"], m["unissued_arrivals"], m["invariant_ok"], row["storage_comparison"]])
