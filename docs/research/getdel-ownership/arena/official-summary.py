"""N/K within arena policy and one/default within engine, paired by complete set."""
import csv
from pathlib import Path
from statistics import median
import sys
with Path(sys.argv[1]).open() as f:
    rows=list(csv.DictReader(f))
assert len(rows)==32
by={(int(r["rep"]),int(r["stride"]),r["engine"],r["policy"]):r for r in rows}
assert len(by)==32
def metrics(r,k):
    if k=="M/s":return int(r["n"])*1000/int(r["wall_ns"])
    if k in ("cpu_ns","worker_ns"):return int(r[k])/int(r["n"])
    return int(r[k])
print("metric,comparison,ratio,minimum,maximum,below_one,per_set")
for metric in ("M/s","cpu_ns","worker_ns","rss_kib","pss_kib","p95","p99","p999"):
    stride=4 if metric.startswith("p") and metric!="pss_kib" else 0
    ds=[]
    for rep in range(4):
        n,k=([metrics(by[rep,stride,e,p],metric) for p in ("default","one")] for e in ("nazo","kevy"))
        ds.append([n[0]/k[0],n[1]/k[1],n[1]/n[0],k[1]/k[0],(n[1]/k[1])/(n[0]/k[0])])
    for name,q in zip(("N/K-default","N/K-one","N-one/default","K-one/default","ratio-of-ratios"),zip(*ds)):
        print(metric,name,f"{median(q):.6f}",f"{min(q):.6f}",f"{max(q):.6f}",
              sum(v<1 for v in q)," ".join(f"{v:.5f}" for v in q),sep=",")
