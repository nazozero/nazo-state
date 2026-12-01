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
    assert plan["sources"]["baseline"]["source"]=="c0e4b1f21f1eb214c9b0a956e886fdca0f468d61"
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
    assert len(rows)==len(jobs)==216 and len({j["id"] for j in jobs})==len(jobs)
    records=[]
    for j,r in zip(jobs,rows,strict=True):
        arm=j["arm"]; op=j["op"]; observer=j["observer"]; n=j["work"]; arity=j["arity"]
        assert r["id"]==j["id"] and r["n"]==n and r["arity"]==arity and r["plan_sha256"]==key
        assert r["oracle_keys"]==1024 and r["cpu_ns"]>0 and r["wall_ns"]>0
        assert op in ("replace","delete")
        assert r["checksum"] == (n*arity if op=="delete" else 0)
        flavor="common-count" if observer=="allocation" else "common"
        assert plan["sources"][arm]["elfs"][flavor]["sha256"]==j["elf_sha256"]
        assert j["command"][-1]==j["api"]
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
        if observer=="allocation" and j["api"]=="dynamic": assert alloc[0]>=n
        h= lambda q: quantile(bins,q,n) if samples else None
        assert not samples or n>=100000
        records.append({"id":r["id"],"cell":j["cell"],"round":j["round"],"arm":arm,"api":j["api"],"elf_sha256":j["elf_sha256"],"observer":observer,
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
            contrasts=[("new_over_old", ("baseline","dynamic"), ("candidate","dynamic"))]
            if cell!="replace64":
                contrasts.append(("new_dynamic_over_static", ("candidate","static"), ("candidate","dynamic")))
            if cell=="delete64":
                contrasts.append(("old_dynamic_over_static", ("baseline","static"), ("baseline","dynamic")))
            for contrast,ref,tested in contrasts:
                pairs=[]
                numerator_first=[]
                for rep in range(1,7):
                    selected=[r for r in group if r["round"]==rep]
                    b,c=(next(x for x in selected if (x["arm"],x["api"])==arm) for arm in (ref,tested))
                    i,j=selected.index(b),selected.index(c)
                    assert abs(i-j)==1
                    numerator_first.append(j<i)
                    assert b["work"]==c["work"] and b["checksum"]==c["checksum"] and b["latency_samples"]==c["latency_samples"]
                    assert (b["arm"]==c["arm"]) == (b["elf_sha256"]==c["elf_sha256"])
                    pairs.append((b,c))
                assert sum(numerator_first)==3
                for metric in fields:
                    baseline=[b[metric] for b,c in pairs]
                    candidate=[c[metric] for b,c in pairs]
                    diffs=[y-x for x,y in zip(baseline,candidate,strict=True)]
                    raw=[y/x if x else None for x,y in zip(baseline,candidate,strict=True)]
                    valid=all(v is not None for v in raw)
                    med=statistics.median(raw) if valid else None
                    floor=metric=="ops_per_s"
                    cutoff=(0.95 if floor else (1.10 if obs=="latency" else 1.05)) if obs!="allocation" else None
                    ratios.append({"cell":cell,"contrast":contrast,"observer":obs,"metric":metric,
                                   "denominator":"/".join(ref),"numerator":"/".join(tested),"baseline_median":statistics.median(baseline),
                                   "candidate_median":statistics.median(candidate),"median_difference":statistics.median(diffs),
                                   "median_ratio":med,"low":min(raw) if valid else None,"high":max(raw) if valid else None,
                                   "adverse_pairs":sum(a<0 if floor else a>0 for a in diffs),
                                   "threshold":cutoff, "review":((med<cutoff if floor else med>cutoff) if cutoff is not None and med is not None else None),
                                   **{f"ratio_{i}":v for i,v in enumerate(raw,1)}, **{f"diff_{i}":v for i,v in enumerate(diffs,1)}})
    save(out,"ratios.csv",ratios)
    print(len(records),"fixed-work processes,",len(ratios),"metric rows,",sum(x["latency_samples"] for x in records),"latency observations.")
    print("Breaches:",[(r["cell"],r["contrast"],r["metric"]) for r in ratios if r["review"]])
    entries={(r["cell"],r["contrast"],r["metric"]):r for r in ratios}
    small={}
    for cell in ("replace2","delete2"):
        m=lambda metric:entries[cell,"new_over_old",metric]
        small[cell]={"fewer_allocations":m("alloc_op")["median_difference"]<0,
                     "higher_throughput":m("ops_per_s")["median_ratio"]>1,
                     "less_cpu":m("cpu_ns_op")["median_ratio"]<1}
    large={}
    for contrast in ("old_dynamic_over_static","new_dynamic_over_static"):
        large[contrast]={"higher_throughput":entries["delete64",contrast,"ops_per_s"]["median_ratio"]>1,
                         "less_cpu":entries["delete64",contrast,"cpu_ns_op"]["median_ratio"]<1}
    flags=[{"cell":r["cell"],"metric":r["metric"],"ratio":r["median_ratio"],"adverse_pairs":r["adverse_pairs"]}
           for r in ratios if r["review"] and r["contrast"]=="new_over_old"]
    (out/"gate-summary.json").write_text(json.dumps({"two_key":small,"delete64_dynamic_vs_static":large,
        "review_old_new":flags,"all_directional_requirements_met":all(all(v.values()) for v in list(small.values())+list(large.values()))},
        indent=2)+"\n")
if __name__=="__main__":main()
