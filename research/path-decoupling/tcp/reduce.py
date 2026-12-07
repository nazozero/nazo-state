import csv
import json
import statistics as st
import sys
from pathlib import Path

out = Path(sys.argv[1])
rows = [json.loads(l) for l in (out / "raw.jsonl").read_text().splitlines()]
profiles = list(dict.fromkeys(row["profile"] for row in rows))
rounds = sorted(set(row["round"] for row in rows))
arms = ["baseline", "candidate", "a1", "a2", "kevy", "kivi", "redis", "valkey"]
def metrics(row):
    return dict(ops_s=row["ops"] * 1e9 / row["ns"],
                p99_us=row["batch_p99_ns"] / 1e3,
                p999_us=row["batch_p999_ns"] / 1e3,
                cpu_us_op=row["processes_cpu_ticks"] * 1e6 / row["ticks_per_s"] / row["ops"],
                pss_kib=row["after_kib"]["Pss"])
data = {(row["profile"],row["round"],row["arm"]): metrics(row) for row in rows}
assert len(rows) == len(data) == len(profiles) * len(rounds) * len(arms)
def write(file, records):
    with (out / file).open("w", newline="") as f:
        writer = csv.DictWriter(f, list(records[0]))
        writer.writeheader()
        writer.writerows(records)
absolute = []
ratios = []
for p in profiles:
    for arm in arms:
        values = [data[p, r, arm] for r in rounds]
        absolute.append(dict(profile=p, arm=arm, **{m: st.median(v[m] for v in values) for m in values[0]}))
    for num, den in [("candidate", "baseline"), ("a2", "a1")]:
        for metric in values[0]:
            pairs = [(data[p,r,num][metric], data[p,r,den][metric]) for r in rounds]
            series = [n/d for n,d in pairs if d]
            ratios.append(dict(profile=p, comparison=num+"/"+den, metric=metric, valid_pairs=len(series),
                               median=st.median(series) if series else "", minimum=min(series,default=""),
                               maximum=max(series,default=""), larger=sum(n>d for n,d in pairs)))
write("absolute.csv", absolute)
write("pairs.csv", ratios)
print(json.dumps(dict(processes=len(rows), checked_operations=sum(r["ops"] for r in rows)), indent=2))
