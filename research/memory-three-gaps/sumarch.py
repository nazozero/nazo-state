from pathlib import Path
import csv,json
from collections import defaultdict
from statistics import median
p=Path(__file__).resolve().parent;c=defaultdict(dict)
for h in ("0js","78t","bad"):
 rows=[json.loads(l) for l in (p/f"{h}-arch.jsonl").read_text().splitlines()]
 assert len(rows)==192
 for r in rows:
    assert not r["rc"];c[tuple(r[k] for k in ("n","s","a","isa","b","e"))][h,r["r"]]=r["m"]
with (p/"arch.csv").open("w",newline="") as f:
 out=csv.writer(f);out.writerow("threads,shards,alloc,isa,arm,engine,ops_s,cpu_ns,vs_kevy,kevy_wins".split(","))
 for (n,s,a,isa,b,e),v in sorted(c.items()):
    kevy=c[n,s,a,isa,"stock","kevy"]
    x=[val["ops_s"]/kevy[i]["ops_s"] for i,val in v.items()]
    out.writerow([n,s,a,isa,b,e,round(median(i["ops_s"] for i in v.values())),round(median(i["cpu_ns_op"] for i in v.values()),3),round(median(x),4),sum(i>1 for i in x)])
