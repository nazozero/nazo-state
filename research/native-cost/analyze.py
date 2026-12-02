"""Summarize diagnostic counts, elapsed intervals and paired local controls."""
import csv
import json
from pathlib import Path
from statistics import median
root = Path(__file__).resolve().parent
rows = list(csv.reader((root/"results.csv").open()))
guard = list(csv.reader((root/"guard.csv").open()))
assert len(rows)==36 and len(guard)==12
def summary(values):
    return dict(median=median(values),minimum=min(values),maximum=max(values))
def pairs(rows):
    speeds = {}
    for rnd, arm, work, ns in rows:
        assert arm not in speeds.setdefault(int(rnd),{})
        speeds[int(rnd)][arm] = int(work)*1000/int(ns)
    assert set(speeds)==set(range(6))
    ratios=[p["true"]/p["false"] for p in speeds.values()]
    return dict(false_Mops=summary([p["false"] for p in speeds.values()]),
                true_Mops=summary([p["true"] for p in speeds.values()]),
                true_over_false=summary(ratios),true_faster=sum(r>1 for r in ratios))
take=[list(map(int,r[1:])) for r in rows if r[0]=="take"]
assert len(take)==6 and all(t[1]==2048 for t in take)
result=dict(predicate=pairs([r[1:] for r in rows if r[0]=="model"]),guard=pairs(guard),
            take_window_ns_per_sample={name:summary([t[i]/t[1] for t in take]) for i,name in enumerate(["remove","marker","drop","oracle"],2)},
            drop_share_of_sampled_intervals=summary([t[4]/sum(t[2:]) for t in take]))
for tag in ["0","8192"]:
    cs=[list(map(int,r[2:])) for r in rows if r[:2]==["count",tag]]
    assert len(cs)==6 and all(h==8192 and y==(8192 if tag=="0" else 0) for h,y,n in cs)
    result["hit" if tag=="0" else "miss"]=dict(false_eq=summary([n for _,_,n in cs]),per_request=summary([n/8192 for _,_,n in cs]))
pinned=list(csv.reader((root/"pinned.csv").open()))
result["pinned_predicate"]=pairs([r[1:] for r in pinned if r[0]=="model"])
print(json.dumps(result,indent=2))
