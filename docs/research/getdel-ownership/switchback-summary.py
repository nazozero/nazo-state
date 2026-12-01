"""Recompute within-process ratios from the paired periods. Python 3.11+."""
import csv
from pathlib import Path
from statistics import median
import sys

path = Path(sys.argv[1])
with path.open() as f:
    rows = list(csv.DictReader(f))
pairs = {}
for row in rows:
    key = (int(row["stride"]), row["first"], int(row["pair"]))
    arms = pairs.setdefault(key, {})
    assert row["arm"] not in arms
    arms[row["arm"]] = row
assert len(pairs) == 24 and len(rows) == 48
print("stride,metric,pairs,median,min,max,direct_favored,median_first_B,median_first_D")
for stride, metrics in [(0, ["ops/s", "worker_cpu/op"]), (4, ["p95", "p99", "p999"])]:
    for metric in metrics:
        ratios = []
        for (sample, first, pair), arms in sorted(pairs.items()):
            assert set(arms) == {"B", "D"}
            if sample != stride:
                continue
            b, d = arms["B"], arms["D"]
            assert {b["position"], d["position"]} == {"0", "1"}
            for r in (b,d):
                assert int(r["n"]) == 524288
                assert int(r["samples"]) == (0 if stride == 0 else 131072)
            if metric == "ops/s":
                ratio = int(b["wall_ns"]) / int(d["wall_ns"])
            elif metric == "worker_cpu/op":
                ratio = int(d["worker_ns"]) / int(b["worker_ns"])
            else:
                ratio = int(d[metric]) / int(b[metric])
            ratios.append((ratio, first))
        values = [r for r,_ in ratios]
        favored = sum(v > 1 if metric == "ops/s" else v < 1 for v in values)
        print(stride,metric,len(values),*(round(f(values),6) for f in (median,min,max)),favored,
              *(round(median(r for r,g in ratios if g==first),6) for first in ("B","D")),sep=",")
