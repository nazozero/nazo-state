#!/usr/bin/env python3
"""Report the unfiltered within-block ratios for both observers."""
from collections import defaultdict
import csv
import hashlib
import json
from pathlib import Path
from statistics import median
import sys

PRIMARY = {
    "ops_per_s": ("throughput", lambda r: r["operations_per_second"]),
    "cpu_ns_op": ("throughput", lambda r: r["total_cpu_ns_per_operation"]),
    "rss_kib": ("throughput", lambda r: r["client_sampled_peak"]["rss_kib"]),
    "pss_kib": ("throughput", lambda r: r["client_sampled_peak"]["pss_kib"]),
    **{metric: ("latency", lambda r, m=metric: r["latency"][m + "_ns"])
       for metric in ("p95","p99","p999")},
}
METRICS = {
    **PRIMARY,
    "instrumented_ops_per_s": ("latency", PRIMARY["ops_per_s"][1]),
    "instrumented_cpu_ns_op": ("latency", PRIMARY["cpu_ns_op"][1]),
}
root = Path(sys.argv[1])
def lines(p):
    return [json.loads(r) for r in p.read_text().splitlines()]
def write(path, items):
    with path.open("w", newline="") as f:
        table = csv.DictWriter(f, fieldnames=items[0].keys(), lineterminator="\n")
        table.writeheader()
        table.writerows(items)

def summary(rows, pairs):
    index = {(r["repeat"],r["arm"],r["observer"]):r for r in rows}
    assert len(index) == len(rows) == 36
    out = []
    for a,b in pairs:
        for label,(mode,value) in METRICS.items():
            left,right = ([value(index[(i,name,mode)]) for i in range(6)] for name in (a,b))
            ratios = [x/y for x,y in zip(left,right,strict=True)]
            high = label.endswith("ops_per_s")
            wins = sum(x>1 if high else x<1 for x in ratios)
            out.append(dict(cell=rows[0]["cell"], candidate=a, reference=b, metric=label, observer=mode,
                            candidate_median=median(left), reference_median=median(right),
                            ratio_median=median(ratios), ratio_min=min(ratios), ratio_max=max(ratios),
                            favorable=wins, pairs=6, ratios=" ".join(f"{x:.7f}" for x in ratios)))
    return out

plan = json.loads((root/"plan.json").read_text())
rows = lines(root/"rounds.jsonl")
assert len(rows)==len(plan["jobs"])==72
groups = defaultdict(list)
for r,j in zip(rows,plan["jobs"],strict=True):
    assert all(value==r[k] for k,value in j.items() if k!="cmd")
    assert r["operations"]==r["n"] and r["errors"]==0 and r["oracle"]["passed"]
    assert r["warmup_operations"]==32768
    assert r["latency"]["samples"]==(r["n"] if r["observer"]=="latency" else 0)
    groups[r["cell"]].append(r)
assert plan["sources"]["kevy"] == "kevy-embedded 7.0.0"
changes = summary(groups["changing_write_4x4096_65536_256"],
                  [("final1","base-a"),("final1","base-b"),("base-b","base-a")])
tx = summary(groups["tx2_4x64_8192_1"],
             [("final1","base-a"),("final1","kevy"),("base-a","kevy")])
write(root/"seven-metrics.csv", [r for r in changes+tx if r["metric"] in PRIMARY])
write(root/"by-observer.csv", changes+tx)

if len(sys.argv)==3:
    old = Path(sys.argv[2])
    hist = []
    for op,case in [("changing_write",["changing_write",4,4096,65536]),("tx2",["tx2",4,64,8192])]:
        subset=[dict(r,cell=op+"_old_256") for r in lines(old) if r["case"]==case]
        hist.extend(summary(subset, [("final1","base"),("final1","kevy")]))
    write(root/"previous-256.csv", [r for r in hist if r["metric"] in PRIMARY])
    (root/"previous-source.sha256").write_text(hashlib.sha256(old.read_bytes()).hexdigest()+"  combination/rounds.jsonl\n")
