"""Summarize actual executed route comparisons; samples <100,000 do not qualify P99.9."""
from pathlib import Path
import csv,gzip,json,statistics as st
here=Path(__file__).resolve().parent
for folder,a,bases in (("epyc",1,(0,)),("follow","sticky",(0,1))):
    root=here/folder
    p=root/"rounds.jsonl"
    with (p.open() if p.exists() else gzip.open(p.with_suffix(".jsonl.gz"),"rt")) as f:rows=list(map(json.loads,f))
    lookup={(x["kind"],x["rep"],x["phase"],x["spill"]):x for x in rows}
    reps=4 if folder=="epyc" else 3
    with (root/"paired.csv").open("w",newline="") as f:
        w=csv.writer(f,lineterminator="\n")
        w.writerow(("cell","numerator","denominator","metric","abs_arm","abs_ref","paired","wins","pairs","min","max"))
        for cell in ("same","different","four-writers","eight-writers"):
            for b in bases:
                series=[("ops_s","throughput",lambda r:r["ops_s"]),("cpu_ns_op","throughput",lambda r:r["cpu_ns_op"])]
                if "writers" in cell:
                    series += [(key,"throughput",lambda r,k=key:r["rss_pss"][k]) for key in ("rss_kib","pss_kib")]
                    series += [(key,"latency",lambda r,k=key:r["write"][k]) for key in ("p95_ns","p99_ns","p999_ns")]
                for k,phase,fn in series:
                    left,right=([fn(lookup[cell,r,phase,mode]) for r in range(reps)] for mode in (a,b))
                    if None in left+right:
                        w.writerow((cell,a,b,k,None,None,None,None,0,None,None));continue
                    ratios=[x/y for x,y in zip(left,right)]
                    w.writerow((cell,a,b,k,st.median(left),st.median(right),st.median(ratios),sum(rr>1 if k=="ops_s" else rr<1 for rr in ratios),reps,min(ratios),max(ratios)))
