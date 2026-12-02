"""Reduce witnessed Sync receipts, leaving insufficient role sample counts explicitly empty."""
import csv,gzip,json,statistics as st,sys
from pathlib import Path
data=Path(sys.argv[1]); out=Path(sys.argv[2])
with (gzip.open(data,"rt") if data.suffix==".gz" else data.open()) as f:rows=list(map(json.loads,f))
lookup={(x["cell"],x["arm"],x["phase"],x["rep"]):x for x in rows}
assert len(lookup)==len(rows)
with out.open("w",newline="") as f:
    w=csv.writer(f,lineterminator="\n");w.writerow(("cell","arm","reference","role","metric","absolute_arm","absolute_ref","paired","wins","pairs","min","max"))
    for cell in ("four4k","one4k","four64mixed","four4kmixed","eight4k","tail100k"):
        for num,den in (("v2","kevy"),("v2","plain"),("v2","v1"),("plain","kevy"),("v1","kevy")):
            parts=[] if cell=="tail100k" else [("all",x,"throughput",lambda a,x=x:a[x]) for x in ("ops_s","cpu_ns_op","rss_kib","pss_kib","full_cpu_ns","full_wall_ns")]
            roles=["write","read"] if "mixed" in cell else ["write"]
            parts += [(r,m,"latency",lambda a,r=r,m=m:a["roles"][r][m]) for r in roles for m in ("p95_ns","p99_ns","p999_ns")]
            for role,m,phase,get in parts:
                n=2 if cell=="tail100k" else 8
                if any((cell,arm,phase,i) not in lookup for i in range(n) for arm in (num,den)): continue
                a,b=([get(lookup[cell,arm,phase,i]) for i in range(n)] for arm in (num,den))
                if None in a+b:
                    w.writerow((cell,num,den,role,m,None,None,None,None,0,None,None));continue
                rr=[x/y for x,y in zip(a,b)]
                w.writerow((cell,num,den,role,m,st.median(a),st.median(b),st.median(rr),sum(x>1 if m=="ops_s" else x<1 for x in rr),n,min(rr),max(rr)))
