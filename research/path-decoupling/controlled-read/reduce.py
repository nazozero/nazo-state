"""Preserve each independent process as the unit for paired medians."""
import csv
import math
import statistics
import sys
from collections import defaultdict
from pathlib import Path

out=Path(sys.argv[1])
rows=defaultdict(list)
with (out/"samples.csv").open() as f:
    for raw in csv.DictReader(f):
        r={k:int(v) for k,v in raw.items() if k not in ["mode","arm"]}
        assert r["returned_ns"] >= r["issued_ns"] >= r["read_plan_ns"]
        assert r["exit_ns"] >= r["enter_ns"] >= r["plan_ns"]
        rows[raw["mode"], r["round"],raw["arm"]].append(r)
assert len(rows)==48 and all(len(v)==128 for v in rows.values())
def quantile(seq,p): return sorted(seq)[math.ceil(p*len(seq))-1]/1000
outrows=[]
for (mode,rnd,arm),ex in rows.items():
    rec={"mode":mode,"round":rnd,"arm":arm,"reads":len(ex),
         "issued_before_enter":sum(x["issued_ns"]<x["enter_ns"] for x in ex),
         "issued_during_call":sum(x["enter_ns"]<=x["issued_ns"]<x["exit_ns"] for x in ex),
         "issued_after_exit":sum(x["issued_ns"]>=x["exit_ns"] for x in ex),
         "examined":sum(x["examined"] for x in ex)}
    assert sum(rec[k] for k in ["issued_before_enter","issued_during_call","issued_after_exit"])==len(ex)
    for prefix,start,end in [("service","issued_ns","returned_ns"),("scheduled","read_plan_ns","returned_ns"),
                             ("issue_lateness","read_plan_ns","issued_ns"),("sweep","enter_ns","exit_ns")]:
        d=[x[end]-x[start] for x in ex]
        for p in [.5,.95,.99]: rec[f"{prefix}_p{int(p*100)}_us"]=quantile(d,p)
    outrows.append(rec)
def write(path, recs):
    with path.open("w",newline="") as f:
        w=csv.DictWriter(f,fieldnames=recs[0]);w.writeheader();w.writerows(recs)
write(out/"processes.csv",outrows)
metrics=["service_p50_us","service_p95_us","service_p99_us","scheduled_p50_us","scheduled_p95_us","scheduled_p99_us",
         "issue_lateness_p50_us","issue_lateness_p99_us","sweep_p50_us","sweep_p99_us"]
abs_records=[]
pair_records=[]
for mode in ["sweep","idle"]:
    for arm in ["baseline","candidate","a1","a2"]:
        group=sorted([r for r in outrows if (r["mode"],r["arm"])==(mode,arm)],key=lambda r:r["round"])
        rec=dict(mode=mode,arm=arm,reads=sum(r["reads"] for r in group),
                 issued_before_enter=sum(r["issued_before_enter"] for r in group),
                 issued_during_call=sum(r["issued_during_call"] for r in group),
                 issued_after_exit=sum(r["issued_after_exit"] for r in group))
        for metric in metrics: rec[metric]=statistics.median(r[metric] for r in group)
        abs_records.append(rec)
    for num,den in [("candidate","baseline"),("a2","a1")]:
        for metric in metrics:
            paired=[]
            for rnd in range(1,7):
                group={r["arm"]:r[metric] for r in outrows if r["round"]==rnd and r["mode"]==mode}
                paired.append(group[num]/group[den])
            pair_records.append(dict(mode=mode,comparison=f"{num}/{den}",metric=metric,
                                     median=statistics.median(paired),minimum=min(paired),maximum=max(paired),less=sum(v<1 for v in paired)))
write(out/"absolute.csv",abs_records)
write(out/"pairs.csv",pair_records)
for row in abs_records:
    print(row["mode"],row["arm"],"before/during/after",
          *[row[k] for k in ["issued_before_enter","issued_during_call","issued_after_exit"]],
          "sweep P50, read P50/P95/P99, planned P50/P95/P99 (us)",
          *[round(row[k],3) for k in ["sweep_p50_us","service_p50_us","service_p95_us","service_p99_us",
                                      "scheduled_p50_us","scheduled_p95_us","scheduled_p99_us"]])
