from pathlib import Path
from collections import defaultdict
from statistics import median
import csv,json
p=Path(__file__).resolve().parent;c=defaultdict(dict)
for h in ("0js","78t","bad"):
 rows=[json.loads(l) for l in (p/f"{h}-touch.jsonl").read_text().splitlines()]
 assert len(rows)==160
 for r in rows:
    assert not r["rc"];c[r["n"],r["s"],r["size"],r["d"],r["a"],r["e"]][h,r["r"]]=r["m"]
with (p/"touch.csv").open("w",newline="") as f:
 w=csv.writer(f);w.writerow("threads,shards,bytes,touch,alloc,engine,ops_s,cpu_ns,vs_kevy,wins".split(","))
 for (n,s,size,d,a,e),v in sorted(c.items()):
    ref=c[n,s,size,d,a,"kevy"]
    ratios=[i["ops_s"]/ref[k]["ops_s"] for k,i in v.items()]
    w.writerow([n,s,size,d,a,e,round(median(i["ops_s"] for i in v.values())),round(median(i["cpu_ns_op"] for i in v.values()),2),round(median(ratios),4),sum(i>1 for i in ratios)])
