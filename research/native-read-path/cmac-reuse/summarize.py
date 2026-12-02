#!/usr/bin/env python3
from collections import defaultdict
import csv
import json
from pathlib import Path
from statistics import median
import sys

root = Path(sys.argv[1])
records = [json.loads(line) for line in (root/"rounds.jsonl").read_text().splitlines()]
assert len(records) == 72
cells = defaultdict(dict)
for row in records:
    assert row["keys"] == 65536 and row["payload"] == 64 and row["hit"]
    assert row["ops"] == 2_097_152 * row["workers"]
    assert row["samples"] == (row["ops"]//16 if row["mode"]=="sampled" else 0)
    cell = (row["domain"],row["workers"],row["mode"])
    key = (row["block"],row["engine"])
    assert key not in cells[cell]
    cells[cell][key] = row
assert len(cells) == 4

fields = [
    ("ops_s", lambda r: r["ops"]*1e9/r["wall_ns"]),
    ("cpu_ns_op", lambda r: r["process_ns"]/r["ops"]),
    ("p95_ns", lambda r: r["p95_ns"]),
    ("p99_ns", lambda r: r["p99_ns"]),
    ("p999_ns", lambda r: r["p999_ns"]),
]
summary = []
for (count,workers,mode),data in sorted(cells.items()):
    assert len(data)==18
    for a,b in (("reuse","stock"),("reuse","cmac"),("cmac","stock")):
        for metric,value in fields:
            if mode=="none" and metric.startswith("p") and metric!="process_ns":
                continue
            left,right = ([value(data[(i,arm)]) for i in range(6)] for arm in (a,b))
            ratios = [x/y for x,y in zip(left,right,strict=True)]
            wins = sum(x>1 if metric=="ops_s" else x<1 for x in ratios)
            summary.append(dict(domain=count,workers=workers,mode=mode,candidate=a,reference=b,metric=metric,
                                candidate_median=median(left),reference_median=median(right),
                                ratio_median=median(ratios),ratio_min=min(ratios),ratio_max=max(ratios),
                                favorable=wins,ratios=" ".join(f"{x:.7f}" for x in ratios)))
            if a=="reuse" and (mode=="none" or metric=="p999_ns"):
                print(count, workers, a, b, mode, metric,
                      *(f"{v:.4f}" for v in (median(left),median(right),median(ratios),min(ratios),max(ratios))),
                      wins)
with (root/"ratios.csv").open("w",newline="") as f:
    w=csv.DictWriter(f,fieldnames=summary[0].keys(),lineterminator="\n")
    w.writeheader()
    w.writerows(summary)
