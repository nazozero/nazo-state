#!/usr/bin/env python3
"""Summarize retained per-run throughput; do not pool latency percentiles."""
import argparse
import collections
import csv
import json
import statistics
from pathlib import Path

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path)
    parser.add_argument("--case", action="append")
    args = parser.parse_args()
    rows = list(csv.DictReader(args.csv.open()))
    groups = collections.defaultdict(list)
    for row in rows:
        if row["pass"] != "throughput" or (args.case and row["case"] not in args.case):
            continue
        key = tuple(row[k] for k in ["case", "n", "threads", "key_bytes", "payload_bytes"])
        groups[key].append(row)
    output = []
    for key, values in sorted(groups.items()):
        ns = [float(row["ns_per_op"]) for row in values]
        item = dict(zip(["case", "n", "threads", "key_bytes", "payload_bytes"], key))
        item.update(repetitions=len(values), median_ns_per_op=statistics.median(ns),
                    min_ns_per_op=min(ns), max_ns_per_op=max(ns))
        output.append(item)
    print(json.dumps({"source": str(args.csv), "evidence_class": "exploratory_unisolated",
                      "summary": output}, indent=2))

if __name__ == "__main__":
    main()
