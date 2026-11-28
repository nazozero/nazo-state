#!/usr/bin/env python3
"""Summarize the preserved native candidate experiments; Python stdlib only."""
import csv
from collections import defaultdict
from pathlib import Path
from statistics import median

root = Path(__file__).resolve().parent
groups = defaultdict(list)
for path in sorted((root / "results").glob("native-*.csv")):
    with path.open() as source:
        for row in csv.DictReader(source):
            key = tuple(row[k] for k in ("backend", "shards", "threads", "distribution", "read_percent"))
            groups[key].append(row)

print("# Native candidate screening\n")
print("Three short rounds per case. These are bare maps, not complete state engines.\n")
print("**Tail figures use periodic 1-in-512 sampling and can alias periodic work; they are diagnostic estimates.**\n")
print("**Papaya rows below use default fast-barrier.** The supported portable SeqCst configuration was substantially faster on this host; see the feature A/B table in [README](../README.md) and `papaya-{fast,seqcst}.csv`. Do not infer an inherent lock-free write limit from the default-feature rows.\n")
print("| Backend | Shards | Threads | Distribution | Reads % | Median Mops/s | Median sampled P99 ns | Median CPU cores |")
print("|---|---:|---:|---|---:|---:|---:|---:|")
for key, rows in sorted(groups.items()):
    throughput = median(float(row["ops_per_sec"]) for row in rows) / 1e6
    tail = median(int(row["p99_sample_ns"]) for row in rows)
    cores = median(float(row["cpu_cores"]) for row in rows)
    print("| " + " | ".join(key) + f" | {throughput:.2f} | {tail:.0f} | {cores:.2f} |")
