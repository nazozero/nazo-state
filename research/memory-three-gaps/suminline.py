import csv,json
from pathlib import Path
from collections import defaultdict
from statistics import median
p=Path(__file__).resolve().parent;c=defaultdict(dict)
for h in ("0js","78t","bad"):
 rows=[json.loads(l) for l in (p/f"{h}-inline.jsonl").read_text().splitlines()]
 assert len(rows)==144
 for r in rows:
    assert not r["rc"];c[r["n"],r["s"],r["a"],r["e"],r["b"]][h,r["r"]]=r["m"]
with (p/"inline.csv").open("w",newline="") as f:
 w=csv.writer(f);w.writerow("threads,shards,alloc,engine,build,ops_s,cpu_ns,vs_kevy,wins".split(","))
 for (n,s,a,e,b),v in sorted(c.items()):
    ref=c[n,s,a,"kevy","hold-stock"]
    ds=[t["ops_s"]/ref[k]["ops_s"] for k,t in v.items()]
    w.writerow([n,s,a,e,b,round(median(t["ops_s"] for t in v.values())),round(median(t["cpu_ns_op"] for t in v.values()),2),round(median(ds),4),sum(i>1 for i in ds)])
