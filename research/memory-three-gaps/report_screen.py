from pathlib import Path
from collections import defaultdict
from statistics import median
import csv,json
p=Path(__file__).resolve().parent
c=defaultdict(dict)
for h in ("0js","78t","bad"):
 rows=[json.loads(s) for s in (p/f"{h}-screen.jsonl").read_text().splitlines()]
 assert len(rows)==136
 for row in rows:
    assert not row["rc"]
    c[row["work"],row["callers"],row["shards"],row["b"],row["a"],row["e"]][h,row["r"]]=row["m"]
with (p/"screen.csv").open("w",newline="") as f:
 out=csv.writer(f);out.writerow("work,threads,shards,build,alloc,engine,ops_s,cpu_ns,load_ms,life_ms,vs_ref,ref_wins,vs_kevy,kevy_wins".split(","))
 for (w,t,s,b,a,e),vals in sorted(c.items()):
    ref=c[w,t,s,"ref","sys",e]
    kevy=c[w,t,s,b if b=="v3" else "ref",a,"kevy"]
    def comp(control):
        x=[v["ops_s"]/control[i]["ops_s"] for i,v in vals.items()]
        assert len(x)==12
        return round(median(x),4),sum(i>1 for i in x)
    def m(k,div=1):return round(median(v[k] for v in vals.values())/div,3)
    out.writerow([w,t,s,b,a,e,m("ops_s"),m("cpu_ns_op"),m("load_ns",1e6),m("lifecycle_ns",1e6),*comp(ref),*comp(kevy)])
