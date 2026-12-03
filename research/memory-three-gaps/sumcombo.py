from pathlib import Path
import csv,json
from statistics import median
from collections import defaultdict
p=Path(__file__).resolve().parent
def report(suite,expected):
 c=defaultdict(dict)
 for h in ("0js","78t","bad"):
    rows=[json.loads(l) for l in (p/f"{h}-{suite}.jsonl").read_text().splitlines()]
    assert len(rows)==expected
    for r in rows:
        assert not r["rc"];c[r["work"],r["n"],r["s"],r["a"],r["b"],r["e"],r["timed"]][h,r["r"]]=r["m"]
 with (p/(suite+".csv")).open("w",newline="") as f:
    out=csv.writer(f);out.writerow("work,threads,shards,alloc,build,engine,ops_s,cpu_ns,rss_kib,pss_kib,p95_ns,p99_ns,p999_ns,vs_kevy,kevy_wins".split(","))
    for (work,n,s,a,b,e,t),v in sorted(c.items()):
        if t:continue
        ref=c[work,n,s,a,"stock","kevy",False]
        tt=c[work,n,s,a,b,e,True]
        def md(cell,k):
            vals=[r[k] for r in cell.values() if r[k] is not None]
            return round(median(vals),3) if vals else ""
        rr=[r["ops_s"]/ref[i]["ops_s"] for i,r in v.items()]
        out.writerow([work,n,s,a,b,e,*[md(v,k) for k in ("ops_s","cpu_ns_op","rss_kib","pss_kib")],*[md(tt,k) for k in ("p95_ns","p99_ns","p999_ns")],round(median(rr),4),sum(x>1 for x in rr)])
if __name__=="__main__":
 report("combine",432)
 if (p/"bad-tier.jsonl").exists():report("tier",192)
