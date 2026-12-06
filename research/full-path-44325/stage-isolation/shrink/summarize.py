import json
from pathlib import Path
from statistics import median
rows=[json.loads(s) for s in Path("results.jsonl").read_text().splitlines()]
by={(r["kind"],r["target"],r["round"],r["arm"]):r for r in rows}
assert len(by)==len(rows)
for target in (1024,2048,65536,1048576):
    print(target,"keys after refill")
    for kind,n in (("timing",6),("count",3)):
        pairs=[(by[kind,target,r,"hold"],by[kind,target,r,"trim"]) for r in range(n)
               if all((kind,target,r,arm) in by for arm in ("hold","trim"))]
        if not pairs: continue
        if kind=="timing":
            metrics=("after_pss","refilled_pss","shrink_ns","refill_ns")
        else:
            metrics=("large_calls","large_alloc_bytes")
        for key in metrics:
            hold,trim=(median(pair[a][key] for pair in pairs) for a in (0,1))
            print(f" {key}: {hold:.0f} -> {trim:.0f}; {len(pairs)} pairs")
        if kind=="timing":
            print(" total_delta_ns:",round(median(
                b["shrink_ns"]+b["refill_ns"]-a["shrink_ns"]-a["refill_ns"] for a,b in pairs)))
