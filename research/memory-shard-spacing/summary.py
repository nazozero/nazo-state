import csv,json,sys
from pathlib import Path
from statistics import median
from collections import defaultdict
root=Path(__file__).resolve().parent
for suite in ("layout","alloc"):
    cells=defaultdict(dict)
    for host in ("0js","78t","bad"):
        rows=[json.loads(l) for l in (root/f"{host}-{suite}.jsonl").read_text().splitlines()]
        assert len(rows)==(80 if suite=="layout" else 168)
        for r in rows:
            assert not r["status"]
            k=(r["work"],r["shards"],r["callers"],r["timed"],r["arm"],r["engine"])
            cells[k][host,r["r"]]=r["m"]
    with (root/f"{suite}.csv").open("w",newline="") as f:
        out=csv.writer(f)
        out.writerow("work,shards,callers,timed,arm,engine,ops_s,cpu_ns_op,p99_ns,p999_ns,rss_kib,pss_kib,life_ms,paired_base,base_wins,paired_kevy,kevy_wins".split(","))
        for k,c in sorted(cells.items()):
            work,s,n,t,a,e=k
            default="system" if suite=="alloc" else "base"
            control=cells[work,s,n,t,default,e]
            kevy=cells[work,s,n,t,a if suite=="alloc" else "base","kevy"]
            assert len(c)==len(control)==len(kevy)==12
            def read(name,scale=1):
                v=[x[name]/scale for x in c.values() if x.get(name) is not None]
                return round(median(v),3) if v else ""
            def ratio(ref):
                ratios=[v["ops_s"]/ref[i]["ops_s"] for i,v in c.items()]
                return round(median(ratios),4),sum(x>1 for x in ratios)
            out.writerow([*k,read("ops_s"),read("cpu_ns_op"),read("p99_ns"),read("p999_ns"),read("rss_kib"),read("pss_kib"),read("lifecycle_ns",1e6),*ratio(control),*ratio(kevy)])
