"""Summarize the four unpooled, paired policy comparisons in each cell."""
import csv
from pathlib import Path
from statistics import median
import sys

path = Path(sys.argv[1])
with path.open() as f:
    rows = list(csv.DictReader(f))
assert len(rows) == 64
data = {}
for r in rows:
    key = r["producer"],r["op"],int(r["sample"]),int(r["rep"]),r["policy"]
    assert key not in data
    assert int(r["verified"]) == int(r["n"]) == 524288
    assert int(r["release_samples"]) == int(r["samples"]) == (131072 if key[2] else 0)
    assert (r["position"] == "0") == ((key[3] % 2 == 0) == (r["policy"] == "default"))
    data[key] = r

def metric(r, name):
    if name == "M/s":
        return int(r["n"]) * 1000 / int(r["wall_full_ns"])
    if name in ("release_p999","p999"):
        return int(r[name])/1000
    if name == "dPSS":
        return (int(r["retained_memory_pss_kib"])-int(r["before_pss_kib"]))/1024
    if name == "PSS":
        return int(r["retained_memory_pss_kib"])/1024
    return int(r[name])/int(r["n"])

print("producer,op,metric,median_default,median_one,median_paired_one_over_default,min_ratio,max_ratio,one_lower")
for producer in ("central","rotate"):
    for op in ("getdel","hold"):
        for name in ("M/s","worker_full_ns","process_ns","cleanup_worker_ns","dPSS","PSS","p999","release_p999"):
            stride = 4 if name in ("p999","release_p999") else 0
            samples = [[metric(data[producer,op,stride,i,policy],name) for i in range(4)] for policy in ("default","one")]
            default, one = samples
            paired = [b/a for a,b in zip(default,one) if a>0]
            report = [median(paired), min(paired), max(paired)] if len(paired)==4 else [None]*3
            out = [median(default), median(one), *report]
            print(producer,op,name,*["" if v is None else f"{v:.6f}" for v in out],sum(b<a for a,b in zip(default,one)),sep=",")
