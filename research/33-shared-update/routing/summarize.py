#!/usr/bin/env python3
"""Reduce independent throughput and latency arms, preserving within-table comparisons."""
import csv
import json
import statistics
import sys
from collections import defaultdict
from pathlib import Path

raw = Path(sys.argv[1])
out = Path(sys.argv[2])
out.mkdir(exist_ok=True)
groups = defaultdict(list)
pairs = defaultdict(list)
for file in sorted(raw.glob("*.jsonl")):
    if file.name == "commands.jsonl":
        continue
    rows = [json.loads(s) for s in file.read_text().splitlines()]
    if not rows:
        continue
    assert len(rows) == 6
    cases = {r["case"]: r for r in rows}
    for row in rows:
        groups[(row["engine"],row["mode"],row["offered_ops_s"] or 0,row["case"])].append(row)
    if rows[0]["mode"] == "plain":
        for lhs, rhs in [("four-private","four-owned"),("four-shared","four-private"),
                         ("one-private","four-private"),("one-shared","one-private"),
                         ("one-owned","four-owned")]:
            a, b = cases[lhs], cases[rhs]
            pairs[(a["engine"],f"{lhs}/{rhs}")].append((a["ops_s"]/b["ops_s"],a["cpu_ns_op"]/b["cpu_ns_op"]))

def med(rowset, *fields):
    vals = list(rowset)
    for field in fields:
        vals = [v[field] for v in vals if v is not None]
    vals = [v for v in vals if v is not None]
    return round(statistics.median(vals), 5) if vals else None

metrics = []
for (engine, mode, rate, case), rows in sorted(groups.items()):
    r = dict(engine=engine, mode=mode, offered=rate, case=case, reps=len(rows),
             ops_s=med(rows,"ops_s"), cpu_ns_op=med(rows,"cpu_ns_op"),
             rss_kib=med(rows,"rss_kib_ready"), pss_kib=med(rows,"pss_kib_ready"),
             owner_changes=med(rows,"exact_key_owner_changes"), adjacent=med(rows,"adjacent_returns"))
    for phase in ["api","response"]:
        for p in ["p95_ns","p99_ns","p999_ns"]:
            r[f"{phase}_{p}"] = med(rows,phase,p)
    metrics.append(r)
def write(path,rows):
    with path.open("w",newline="") as f:
        writer = csv.DictWriter(f,list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
write(out/"summary.csv",metrics)
paired = []
for (engine, contrast), values in sorted(pairs.items()):
    for i, label in enumerate(["throughput","cpu_op"]):
        xs = [v[i] for v in values]
        paired.append(dict(engine=engine, contrast=contrast, metric=label, rounds=len(xs),
                           median=round(statistics.median(xs),6), min=round(min(xs),6),
                           max=round(max(xs),6), below_one=sum(x<1 for x in xs)))
if paired:
    write(out/"paired.csv",paired)
