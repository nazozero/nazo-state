"""Recompute medians and within-round ratios (LMDB relative to Nazo)."""
import csv
import json
import pathlib
import statistics
import sys

source=pathlib.Path(sys.argv[1]) if len(sys.argv)>1 else pathlib.Path(__file__).parent/"results"/"runs.csv"
rows=[]
for r in csv.DictReader(source.open()):
    s={k:(v if k in ("engine","probe") else int(v)) for k,v in r.items()}
    s["throughput"]=s["calls"]*1e9/s["work_ns"]
    s["cpu_us_op"]=s["work_cpu_ns"]/1000/s["calls"]
    s["full_life_ops_s"]=s["calls"]*1e9/s["total_ns"]
    rows.append(s)
report=[]
for key in sorted(set((r["workers"],r["size"],r["probe"]) for r in rows)):
    w,size,probe=key
    sets={e:sorted([r for r in rows if (r["workers"],r["size"],r["probe"])==key and r["engine"]==e],
                   key=lambda x:x["rep"]) for e in ("nazo","lmdb")}
    a,b=sets.values()
    assert [r["rep"] for r in a]==[r["rep"] for r in b] and len(a)==(5 if probe=="none" else 2)
    m={}
    fields=("throughput","cpu_us_op","rss_kib","pss_kib","reopen_ns","verify_ns","maintenance_ns",
            "compacted_reopen_ns","full_life_ops_s","total_cpu_ns","total_write_bytes","work_allocated","final_allocated")
    if probe=="timed": fields += ("p95_ns","p99_ns","p999_ns")
    for field in fields:
        x=[r[field] for r in a]; y=[r[field] for r in b]
        ratios=[q/p for p,q in zip(x,y)]
        m[field]={"nazo":statistics.median(x),"lmdb":statistics.median(y),
                  "ratio_median":statistics.median(ratios),"ratio_min":min(ratios),"ratio_max":max(ratios),
                  "lmdb_higher":sum(p>1 for p in ratios),"pairs":len(ratios)}
    report.append({"workers":w,"bytes":size,"probe":probe,"measures":m})
print(json.dumps(report,indent=2))
