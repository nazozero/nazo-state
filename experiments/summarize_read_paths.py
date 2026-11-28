#!/usr/bin/env python3
"""Aggregate read-path CSV trials; keep each experiment file separate."""
import argparse
import csv
from collections import defaultdict
from pathlib import Path
import statistics

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("files", type=Path, nargs="*")
p.add_argument("--output", type=Path, default=Path("experiments/results/read-paths-summary.csv"))
a = p.parse_args()
files = a.files or sorted(Path("experiments/results").glob("read-paths-[0-9][0-9].csv"))
groups = defaultdict(list)
for file in files:
    for row in csv.DictReader(file.open()):
        key = (file.name, row["candidate"], int(row["shards"]), int(row["threads"]), int(row["read_percent"]), row["distribution"])
        groups[key].append(row)

summaries = []
for key, rows in sorted(groups.items()):
    out = dict(zip(("experiment", "candidate", "shards", "threads", "read_percent", "distribution"), key))
    out["rounds"] = len(rows)
    out["samples_min"] = min(int(r["samples"]) for r in rows)
    out["fixed_shard_bytes"] = int(rows[0]["fixed_shard_bytes"])
    out["record_size"] = int(rows[0]["record_size"])
    for metric in ("ops_per_second", "p95_ns", "p99_ns", "p999_ns", "cpu_cores"):
        values = [float(r[metric]) for r in rows]
        out[metric + "_median"] = statistics.median(values)
        out[metric + "_min"] = min(values)
        out[metric + "_max"] = max(values)
    out["cpu_ns_per_operation_median"] = statistics.median(float(r["cpu_seconds"]) * 1e9 / int(r["operations"]) for r in rows)
    if "preparation_ns" in rows[0]:
        out["preparation_ns_median"] = statistics.median(int(r["preparation_ns"]) for r in rows)
        out["handle_bytes"] = int(rows[0]["handle_bytes"])
        out["preparation_ns_per_completed_operation_median"] = statistics.median(int(r["preparation_ns"]) / int(r["operations"]) for r in rows)
        out["tps_including_preparation_median"] = statistics.median(int(r["operations"]) / (float(r["seconds"]) + int(r["preparation_ns"]) / 1e9) for r in rows)
    summaries.append(out)

if not summaries:
    raise SystemExit("no measurements found")
a.output.parent.mkdir(parents=True, exist_ok=True)
fields = list(summaries[0])
fields += sorted(set().union(*(s.keys() for s in summaries)) - set(fields))
with a.output.open("w", newline="") as file:
    writer = csv.DictWriter(file, fieldnames=fields)
    writer.writeheader()
    writer.writerows(summaries)
print(f"Summarized {sum(map(len, groups.values()))} measurements into {len(summaries)} scenarios: {a.output}")
