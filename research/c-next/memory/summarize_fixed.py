#!/usr/bin/env python3
import argparse,csv,json,statistics
from collections import defaultdict
from pathlib import Path

P=argparse.ArgumentParser()
P.add_argument("rows",type=Path)
P.add_argument("prefix",type=Path)
a=P.parse_args()
rr=[json.loads(x) for x in a.rows.read_text().splitlines()]
rows=[]
for r in rr:
    row={k:r.get(k) for k in ["id","rep","group","arm","pass_name","cpu_mask","operations","warmup_operations","correct","errors","error",
        "elapsed_seconds","ops_per_s","total_ns_op","server_ns_op","client_ns_op","total_cpu_cores","lifecycle_total_ns_op",
        "client_elf_sha256","server_elf_sha256","plan_sha256","raw_sha256","stderr_sha256"]}
    if r.get("correct"):
        row["elapsed_seconds"]=r["wall_seconds"]
        for scope in ("client","server","total"):
            row.update({f"{scope}_{key}":v for key,v in r["memory_peaks"][scope].items()})
        row.update({"batch_"+k:v for k,v in r["latency"]["aggregate"].items()})
    rows.append(row)
def write(target, rows):
    keys=list(dict.fromkeys(k for row in rows for k in row))
    with target.open("w",newline="") as f:
        w=csv.DictWriter(f,keys)
        w.writeheader()
        w.writerows(rows)
write(a.prefix.with_suffix(".csv"),rows)
v={(r["group"],r["arm"],r["pass_name"],r["cpu_mask"],r["rep"]):r for r in rows if r.get("correct")}
contexts=defaultdict(list)
for ident,row in v.items():
    contexts[ident[:-1]].append(row)
metrics=["ops_per_s","total_ns_op","server_ns_op","client_ns_op","total_cpu_cores","total_rss_kib","total_pss_kib","batch_p95_ns","batch_p99_ns","batch_p999_ns"]
agg=[]
for key,S in contexts.items():
    out=dict(zip(["group","arm","mode","cpu_mask"],key))
    out["n"]=len(S)
    for metric in metrics:
        vals=[x[metric] for x in S if x[metric] is not None]
        if len(vals)==len(S):
            out[metric]=statistics.median(vals)
    out["min_batches"]=min(x["batch_samples"] for x in S)
    agg.append(out)
write(Path(str(a.prefix)+"-medians.csv"),agg)
groups=[]
for group in ("seconds","fixed"):
    for mode in ["throughput","latency"]+(["clock"] if group=="fixed" else []):
        left=(group,"candidate",mode,"4,5,6,7,8")
        right=(group,"legacy",mode,"4,5,6,7,8")
        groups.append((f"{group} candidate/legacy {mode}",left,right))
for arm in ["candidate","legacy"]:
    for mode in ["clock","latency"]:
        groups.append((f"fixed {arm} {mode}/none",("fixed",arm,mode,"4,5,6,7,8"),("fixed",arm,"throughput","4,5,6,7,8")))
    groups.append((f"cpu-control {arm} 1/5",("cpu-control",arm,"throughput","4"),("cpu-control",arm,"throughput","4,5,6,7,8")))
ratios=[]
for key,left,right in groups:
    means=[]
    for metric in metrics:
        pairs=[]
        for rep in range(1,6):
            x,y=(v.get((*group,rep)) for group in (left,right))
            if x and y and x[metric] is not None and y[metric]:
                pairs.append((rep,x[metric]/y[metric]))
        if not pairs: continue
        vals=[x[1] for x in pairs]
        ratio=dict(comparison=key,metric=metric,n=len(vals),median=statistics.median(vals),low=min(vals),high=max(vals),
            raw_ratios=" ".join(f"{rep}:{x:.8f}" for rep,x in pairs))
        ratios.append(ratio)
        if metric in ("ops_per_s","total_ns_op","total_cpu_cores","batch_p999_ns"):
            means.append(f"{metric}={ratio['median']:.3f}[{ratio['low']:.3f},{ratio['high']:.3f}] n={ratio['n']}")
    if means:
        print(key,":"," ".join(means))
write(Path(str(a.prefix)+"-ratios.csv"),ratios)

