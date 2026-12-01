#!/usr/bin/env python3
import argparse,csv,gzip,json,statistics
from collections import Counter,defaultdict
from pathlib import Path

p=argparse.ArgumentParser()
p.add_argument("input",type=Path)
p.add_argument("output",type=Path)
a=p.parse_args()
data=a.input.read_bytes()
if a.input.suffix==".gz":
    data=gzip.decompress(data)
rows=[json.loads(x) for x in data.splitlines()]
good=[]
assert len(rows)==20 and all("error" not in r for r in rows)
for r in rows:
    row={k:r[k] for k in ["rep","arm","trace","offered","completed","dropped","before_cutoff","drained","commands","ops_per_s",
        "total_ns_op","lifecycle_ns","lifecycle_cpu_ns","errors","plan_sha256","loader_elf_sha256","server_elf_sha256","stdout_sha256","stderr_sha256"]}
    row["client_ns_op"]=r["client_cpu_ns"]/r["commands"]
    row["server_ns_op"]=r["server_cpu_ns"]/r["commands"]
    row.update(r["peak"])
    for role,h in r["stages"].items():
        row.update({role+"_"+k:v for k,v in h.items()})
    if r["trace"]:
        witness=r["witness"]
        row.update(witness=witness.get("classification",witness["status"]),trace_sha256=r["trace_sha256"])
        for state in ["first","in_progress_at_enqueue","first_generator_late"]:
            v=witness.get(state)
            if v:
                for k,x in v.items():
                    row[state+"_"+k]=x
    good.append(row)
def write(path,rows):
    with path.open("w",newline="") as w:
        wr=csv.DictWriter(w,list(dict.fromkeys(k for d in rows for k in d)))
        wr.writeheader()
        wr.writerows(rows)
write(a.output/"open-rounds.csv",good)
groups=defaultdict(list)
for r in good:
    groups[r["arm"],r["trace"]].append(r)
metrics=["ops_per_s","total_ns_op","server_ns_op","client_ns_op","total_rss_kib","total_pss_kib","dropped","drained"]
stages=["producer_lateness","user_fifo","encode","tcp_request_wall","due_to_reply"]
metrics += [f"{m}_{q}" for m in stages for q in ["p95","p99","p999"]]
med=[]
for (arm,tr),grp in groups.items():
    assert len(grp)==5
    row=dict(arm=arm,trace=tr,n=len(grp),min_samples=min(r["completed"] for r in grp))
    for m in metrics:
        vals=[r[m] for r in grp if r[m] is not None]
        if len(vals)==len(grp):
            row[m+"_median"]=statistics.median(vals)
            row[m+"_low"]=min(vals)
            row[m+"_high"]=max(vals)
    if tr:
        row["witness_counts"]=json.dumps(Counter(r["witness"] for r in grp),ensure_ascii=False,sort_keys=True)
    med.append(row)
write(a.output/"open-medians.csv",med)
ratios=[]
mapping={(r["arm"],r["trace"],r["rep"]):r for r in good}
compares=[
    ("candidate/legacy trace-off",("candidate",False),("legacy",False)),
    ("candidate/legacy trace-on",("candidate",True),("legacy",True)),
    ("candidate trace-on/off",("candidate",True),("candidate",False)),
    ("legacy trace-on/off",("legacy",True),("legacy",False)),
]
for comp,left,right in compares:
    for m in metrics:
        vals=[]
        for rep in range(1,6):
            x,y=(mapping[(*k,rep)] for k in [left,right])
            if x["dropped"] or y["dropped"] or x["completed"]!=y["completed"]:
                continue
            if x[m] is not None and y[m] not in (None,0):
                vals.append((rep,x[m]/y[m]))
        if vals:
            v=[x[1] for x in vals]
            ratios.append(dict(comparison=comp,metric=m,n=len(v),median=statistics.median(v),low=min(v),high=max(v),
                ratios=" ".join(f"{rep}:{q:.9f}" for rep,q in vals)))
write(a.output/"open-ratios.csv",ratios)
print([(r["arm"],r["trace"],r["min_samples"],r.get("user_fifo_p999_median"),r.get("due_to_reply_p999_median"),r.get("witness_counts")) for r in med])

