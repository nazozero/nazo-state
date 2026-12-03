from pathlib import Path
import json
from statistics import median
from collections import defaultdict
p=Path(__file__).resolve().parent
c=defaultdict(dict)
for host in ("0js","78t","bad"):
    rows=[json.loads(l) for l in (p/f"{host}-slots.jsonl").read_text().splitlines()]
    assert len(rows)==24
    for row in rows:
        assert not row["status"]
        c[row["jem"],row["arm"]][host,row["r"]]=row["m"]
for (j,a),v in sorted(c.items()):
    kev=c[j,"kevy"]
    ratios=[x["ops_s"]/kev[k]["ops_s"] for k,x in v.items()]
    print(j,a,round(median(x["ops_s"] for x in v.values())),round(median(x["cpu_ns_op"] for x in v.values()),1),round(median(ratios),3),sum(x>1 for x in ratios))
