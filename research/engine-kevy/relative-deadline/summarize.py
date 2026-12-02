#!/usr/bin/env python3
"""Recompute all six-block comparisons and the allocation census."""
import csv
import json
from pathlib import Path
from statistics import median
import sys

path = Path(sys.argv[1])
def lines(name):
    return [json.loads(x) for x in (path/name).read_text().splitlines()]

rows = lines("rounds.jsonl")
assert len(rows) == 72
data = {(r["work"],r["repeat"],r["arm"]): r for r in rows}
assert len(data) == 72
for r in rows:
    assert r["all_deadlines_verified"] and r["ops"] == (8_388_608 if r["work"]<2 else 65_536)
    if r["arm"] != "prod":
        assert r["geometry"] == [56 if r["arm"]=="packed" else 64, 128, 131_072, 0, 0]
metrics = {
    "mops_s": lambda r:r["ops"]*1000/r["wall_ns"],
    "cpu_ns_per_op": lambda r:r["cpu_ns"]/r["ops"],
    "rss_kib": lambda r:r["rss_pss"][0],
    "pss_kib": lambda r:r["rss_pss"][1],
}
out = []
for work,name in enumerate(("plain_read","ttl_read","first_expiration","renewal")):
    for a,b in (("packed","absolute"),("packed","prod"),("absolute","prod")):
        for label,value in metrics.items():
            left,right = ([value(data[(work,rep,arm)]) for rep in range(6)] for arm in (a,b))
            ratios = [x/y for x,y in zip(left,right,strict=True)]
            wins = sum(x > 1 if label=="mops_s" else x < 1 for x in ratios)
            out.append(dict(work=name, candidate=a, reference=b, metric=label,
                            candidate_median=median(left), reference_median=median(right),
                            ratio_median=median(ratios), ratio_min=min(ratios), ratio_max=max(ratios),
                            wins=wins,pairs=6,ratios=" ".join(f"{x:.7f}" for x in ratios)))
with (path/"ratios.csv").open("w",newline="") as f:
    table=csv.DictWriter(f,fieldnames=out[0].keys(),lineterminator="\n")
    table.writeheader()
    table.writerows(out)

geometry = lines("geometry.jsonl")
assert len(geometry) == 9
for arm in ("prod","absolute","packed"):
    sample = [r for r in geometry if r["arm"]==arm]
    assert len(sample)==3
    for r in sample:
        assert r["first"] == r["renew"] == r["far_renew"] == r["past_set"] == r["far_reuse"] == [0,0,0,0]
        assert r["far_first"] == ([1,0,0,64] if arm=="packed" else [0,0,0,0])
        assert r["init"] == [257,0,0,7_507_968 if arm=="packed" else 8_556_544]
        assert r["fill"] == [65_536,0,0,4_194_304]
        if arm=="packed":
            assert r["far_geometry"] == [56,128,131_072,1,64]
            assert r["removed_geometry"] == [56,128,131_072,0,64]
