#!/usr/bin/env python3
"""Validate all paired native observations, source receipts, units, tails and size."""
import argparse
import csv
import hashlib
import json
import math
from pathlib import Path
import statistics

def digest(p): return hashlib.sha256(p.read_bytes()).hexdigest()

def save(out,name,data):
    with (out/name).open("w",newline="") as f:
        csvout=csv.DictWriter(f,fieldnames=list(data[0]))
        csvout.writeheader()
        csvout.writerows(data)

def quantile(bins, frac, n):
    target=math.ceil(n*frac)
    seen=0
    for ns,count in bins:
        seen+=count
        if seen>=target:return ns
    raise ValueError("incomplete histogram")

def main():
    p=argparse.ArgumentParser()
    p.add_argument("out",type=Path)
    args=p.parse_args()
    out=args.out
    plan=json.loads((out/"plan.json").read_bytes())
    key=digest(out/"plan.json")
    here=Path(__file__).resolve().parent
    assert plan["driver_sha"]==digest(here/"panel.py")
    assert plan["sources"]["baseline"]["source"]=="ed12cff7f682729ae020bfb4974e022b6c8030c6"
    sizes=[]
    for arm,identity in plan["sources"].items():
        assert identity["native_driver"]==digest(here/"native.rs")
        assert identity["consumer_driver"]==digest(here/"consumer.rs")
        assert identity==json.loads((out/(arm+"-build.json")).read_bytes())
        for name,d in identity["elfs"].items():
            sizes.append(dict(arm=arm,consumer=name,source=identity["source"],sha256=d["sha256"],file_bytes=d["bytes"],text_bytes=d["text_bytes"],smoke=d.get("smoke")))
    save(out,"sizes.csv",sizes)
    rows=[json.loads(line) for line in (out/"raw.jsonl").read_text().splitlines()]
    jobs=plan["jobs"]
    assert len(rows)==len(jobs)==324 and len({j["id"] for j in jobs})==len(jobs)
    records=[]
    for j,r in zip(jobs,rows,strict=True):
        arm=j["arm"]; op=j["op"]; observer=j["observer"]; n=j["work"]; arity=j["arity"]
        assert r["id"]==j["id"] and r["n"]==n and r["arity"]==arity and r["plan_sha256"]==key
        assert r["oracle_keys"]==1024 and r["cpu_ns"]>0 and r["wall_ns"]>0
        generations=n//(1024//arity)
        if op=="get": expected=523776*generations
        elif op in ("update","tx2"):expected=523776*generations+1024*generations*(generations+1)//2
        elif op=="delete":expected=n*arity
        elif op=="replace":expected=0
        else: raise ValueError(op)
        assert r["checksum"]==expected
        flavor="dynamic" if arm=="candidate" and op in ("replace","delete") else "common"
        if observer=="allocation": flavor+="-count"
        assert plan["sources"][arm]["elfs"][flavor]["sha256"]==j["elf_sha256"]
        bins=r["bins"]
        assert all(a[0]<b[0] for a,b in zip(bins,bins[1:]))
        assert all(isinstance(x,int) and x>=0 and isinstance(c,int) and c>0 for x,c in bins)
        samples=sum(v for _,v in bins)
        assert samples==(n if observer=="latency" else 0)
        mem=r["memory_samples"]
        assert len(mem)>=2 if observer=="throughput" else len(mem)==0
        assert all(0 < pss <= rss for rss,pss in mem)
        alloc=r["allocations"]
        assert len(alloc)==4 and all(isinstance(i,int) and i>=0 for i in alloc)
        if observer!="allocation": assert alloc==[0,0,0,0]
        if observer=="allocation" and flavor=="dynamic-count": assert alloc[0]>=n
        h= lambda q: quantile(bins,q,n) if samples else None
        assert not samples or n>=100000
        records.append({"id":r["id"],"cell":j["cell"],"round":j["round"],"arm":arm,"observer":observer,
                        "work":n,"arity":arity,"key_positions":n*arity,"verified_keys":r["oracle_keys"],"checksum":r["checksum"],
                        "ops_per_s":n*1e9/r["wall_ns"] if observer=="throughput" else None,
                        "cpu_ns_op":r["cpu_ns"]/n if observer=="throughput" else None,
                        "rss_kib":max((rss for rss,pss in mem),default=None), "pss_kib":max((pss for rss,pss in mem),default=None),
                        "memory_samples":len(mem),"alloc_op":alloc[0]/n if observer=="allocation" else None,
                        "realloc_op":alloc[1]/n if observer=="allocation" else None,
                        "dealloc_op":alloc[2]/n if observer=="allocation" else None,
                        "requested_bytes_op":alloc[3]/n if observer=="allocation" else None,
                        "latency_samples":samples,"p95_ns":h(.95),"p99_ns":h(.99),"p999_ns":h(.999)})
    save(out,"processes.csv",records)
    metrics={"throughput":["ops_per_s","cpu_ns_op","rss_kib","pss_kib"],
             "allocation":["alloc_op","realloc_op","dealloc_op","requested_bytes_op"],
             "latency":["p95_ns","p99_ns","p999_ns"]}
    ratios=[]
    for cell in dict.fromkeys(j["cell"] for j in jobs):
        for obs,fields in metrics.items():
            group=[r for r in records if r["cell"]==cell and r["observer"]==obs]
            assert len(group)==12 and sum(r["arm"]=="baseline" for r in group[::2])==3
            pairs=[]
            for rep in range(1,7):
                b,c=(next(x for x in group if x["round"]==rep and x["arm"]==arm) for arm in ("baseline","candidate"))
                assert b["work"]==c["work"] and b["checksum"]==c["checksum"] and b["latency_samples"]==c["latency_samples"]
                pairs.append((b,c))
            for metric in fields:
                baseline=[b[metric] for b,c in pairs]
                candidate=[c[metric] for b,c in pairs]
                diffs=[y-x for x,y in zip(baseline,candidate,strict=True)]
                raw=[y/x if x else None for x,y in zip(baseline,candidate,strict=True)]
                valid=all(v is not None for v in raw)
                med=statistics.median(raw) if valid else None
                floor=metric=="ops_per_s"
                cutoff=(0.95 if floor else (1.10 if obs=="latency" else 1.05)) if obs!="allocation" else None
                ratios.append({"cell":cell,"observer":obs,"metric":metric,"baseline_median":statistics.median(baseline),
                               "candidate_median":statistics.median(candidate),"median_difference":statistics.median(diffs),
                               "median_ratio":med,"low":min(raw) if valid else None,"high":max(raw) if valid else None,
                               "adverse_pairs":sum(a<0 if floor else a>0 for a in diffs),
                               "threshold":cutoff, "review":((med<cutoff if floor else med>cutoff) if cutoff is not None and med is not None else None),
                               **{f"ratio_{i}":v for i,v in enumerate(raw,1)}, **{f"diff_{i}":v for i,v in enumerate(diffs,1)}})
    save(out,"ratios.csv",ratios)
    print(len(records),"fixed-work processes,",len(ratios),"metric rows,",sum(x["latency_samples"] for x in records),"latency observations.")
    print("Breaches:",[(r["cell"],r["metric"]) for r in ratios if r["review"]])
if __name__=="__main__":main()
