import json,csv
from pathlib import Path
from collections import defaultdict
from statistics import median
p=Path(__file__).resolve().parent;c=defaultdict(dict)
for h in ("0js","78t","bad"):
 rows=[json.loads(l) for l in (p/f"{h}-invcycles.jsonl").read_text().splitlines()]
 assert len(rows)==8
 for r in rows:
    assert not r["rc"];c[r["e"]][h,r["r"]]=r["m"]
with (p/"invcycles.csv").open("w",newline="") as f:
 w=csv.writer(f); w.writerow("engine,ops_s,life_ms,after_drop_rss_kib,vs_kevy,wins".split(","))
 for e,v in c.items():
    rate=lambda t:t["ops"]*1e9/t["take_ns"]
    ratio=[rate(t)/rate(c["kevy"][k]) for k,t in v.items()]
    w.writerow([e,round(median(rate(t) for t in v.values())),round(median(t["life_ns"] for t in v.values())/1e6,3),median(t["after_drop_rss"] for t in v.values()),round(median(ratio),4),sum(i>1 for i in ratio)])
