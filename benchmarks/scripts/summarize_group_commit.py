#!/usr/bin/env python3
"""Validate the recorded serial/group A/B and export per-run-statistic summaries.

Uses build-time manifest fingerprints, not the mutable checkout's runtime HEAD.
This script reads existing results only; it never builds or runs a benchmark.
"""
import argparse
import collections
import csv
import json
from pathlib import Path
import statistics


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--input", type=Path, default=Path("benchmarks/results/group-commit-ab.jsonl"))
parser.add_argument("--manifest", type=Path)
parser.add_argument("--output-prefix", type=Path)
args = parser.parse_args()
manifest_path = args.manifest or args.input.with_suffix(".commands.json")
manifest = json.loads(manifest_path.read_text())
rows = [json.loads(line) for line in args.input.read_text().splitlines() if line.strip()]
rounds = manifest["arguments"]["rounds"]
assert len(rows) == len(manifest["tasks"]) == 12 * rounds, "incomplete A/B matrix"
groups = collections.defaultdict(dict)
for row, task in zip(rows, manifest["tasks"]):
    c, m = row["config"], row["measurement"]
    implementation, repetition = row["ab_implementation"], row["ab_round"]
    assert (implementation, repetition) == (task["implementation"], task["round"])
    assert row["ab_binary_sha256"] == manifest["binary_sha256"][implementation]
    assert row["ab_baseline_commit"] == manifest["baseline_commit"]
    assert row["harness_version"] >= 2 and c["engine"] == "nazo" and c["mode"] == "durable"
    assert m["errors"] == 0 and m["invariant_ok"] and m["server"] is None
    assert c["sample_every"] == 1 and m["latency"]["samples"] == m["successful_operations"]
    assert m["successful_operations"] == m["attempted_operations"] > 0
    key = implementation, c["workload"], c["threads"]
    assert repetition not in groups[key], "duplicate A/B trial"
    groups[key][repetition] = row

metrics = ["ops_s", "p95_ns", "p99_ns", "p999_ns", "cpu_ns_per_op"]


def values(row):
    m = row["measurement"]
    return {
        "ops_s": m["successful_operations_per_second"],
        **{key: m["latency"][key] for key in ["p95_ns", "p99_ns", "p999_ns"]},
        "cpu_ns_per_op": m["client"]["cpu_seconds"] * 1e9 / m["successful_operations"],
    }


prefix = args.output_prefix or args.input.with_suffix("")
summary_path = Path(str(prefix) + "-summary.csv")
comparison_path = Path(str(prefix) + "-comparisons.csv")
summaries, comparisons = [], []
for workload in ["write", "churn", "incr"]:
    for threads in [1, 8]:
        by_implementation = {}
        for implementation in ["serial", "group"]:
            trials = groups[implementation, workload, threads]
            assert set(trials) == set(range(rounds)), "missing repetition"
            ordered = [trials[n] for n in range(rounds)]
            counts = [row["measurement"]["latency"]["samples"] for row in ordered]
            item = dict(implementation=implementation, workload=workload, threads=threads,
                        repetitions=rounds, samples_total=sum(counts),
                        samples_min=min(counts), samples_median=statistics.median(counts),
                        samples_max=max(counts), samples_by_round=json.dumps(counts))
            measured = [values(row) for row in ordered]
            for metric in metrics:
                data = [m[metric] for m in measured]
                item.update({metric + "_median": statistics.median(data),
                             metric + "_min": min(data), metric + "_max": max(data)})
            summaries.append(item)
            by_implementation[implementation] = item
        paired_ratios = []
        for n in range(rounds):
            serial = groups["serial", workload, threads][n]
            group = groups["group", workload, threads][n]
            assert serial["config"] == group["config"], "unmatched workload settings or seed"
            assert serial["harness_version"] == group["harness_version"], "unmatched harness versions"
            assert serial["workload_definition"] == group["workload_definition"]
            paired_ratios.append(values(group)["ops_s"] / values(serial)["ops_s"])
        serial, group = (by_implementation[i] for i in ["serial", "group"])
        comparisons.append(dict(
            workload=workload, threads=threads,
            ratio_of_median_ops=group["ops_s_median"] / serial["ops_s_median"],
            paired_ops_ratio_min=min(paired_ratios),
            paired_ops_ratio_median=statistics.median(paired_ratios),
            paired_ops_ratio_max=max(paired_ratios),
            cpu_ns_per_op_median_ratio=group["cpu_ns_per_op_median"] / serial["cpu_ns_per_op_median"],
            p99_median_ratio=group["p99_ns_median"] / serial["p99_ns_median"],
            p999_median_ratio=group["p999_ns_median"] / serial["p999_ns_median"],
        ))

for path, data in [(summary_path, summaries), (comparison_path, comparisons)]:
    with path.open("w", newline="") as output:
        writer = csv.DictWriter(output, fieldnames=list(data[0]))
        writer.writeheader()
        writer.writerows(data)
print(f"Validated {len(rows)} matched corrected-harness rows and {sum(r['measurement']['latency']['samples'] for r in rows)} operation samples")
print(f"Wrote {summary_path} and {comparison_path}")
