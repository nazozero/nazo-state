from pathlib import Path
from statistics import median
from collections import defaultdict
import csv,json
root=Path(__file__).resolve().parent
cells=defaultdict(dict)
for h in ("0js","78t","bad"):
    rows=[json.loads(s) for s in (root/f"{h}-holdout.jsonl").read_text().splitlines()]
    assert len(rows)==192
    for r in rows:
        assert not r["status"]
        cells[r["work"],r["shards"],r["callers"],r["timed"],r["arm"],r["engine"]][h,r["r"]]=r["m"]
with (root/"holdout.csv").open("w",newline="") as f:
    out=csv.writer(f)
    out.writerow("work,shards,callers,arm,engine,ops_s,cpu_ns_op,rss_kib,pss_kib,p95_ns,p99_ns,p999_ns,paired_base,base_wins,paired_kevy,kevy_wins".split(","))
    for (w,s,n,t,a,e),c in sorted(cells.items()):
        if t:continue
        tail=cells[w,s,n,True,a,e]
        def metric(cell,key):
            arr=[v[key] for v in cell.values() if v[key]!=None]
            return round(median(arr),3) if arr else ""
        def ratios(arm,eng):
            ref=cells[w,s,n,False,arm,eng]
            values=[v["ops_s"]/ref[p]["ops_s"] for p,v in c.items()]
            assert len(values)==12
            return round(median(values),4),sum(x>1 for x in values)
        out.writerow([w,s,n,a,e,*[metric(c,k) for k in ("ops_s","cpu_ns_op","rss_kib","pss_kib")],*[metric(tail,k) for k in ("p95_ns","p99_ns","p999_ns")],*ratios("base","nazo"),*ratios("base","kevy")])
