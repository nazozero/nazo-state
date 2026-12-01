
#!/usr/bin/env python3
"""Compress verified results without merging observers, CPU scopes, or role HDRs."""
import argparse,csv,json,statistics
from collections import defaultdict
from pathlib import Path

def med(values): return statistics.median(values)

def flat(r):
    row = {k:r.get(k) for k in ["id","case","pass_name","arm","rep","returncode","correct","error","scope","expected_elf_sha256","plan_sha256","raw_sha256","stderr_sha256","operations","read_commands","write_commands","warmup_operations","verified_keys","churn_pairs","wall_seconds","ops_per_s","server_ns_op","client_ns_op","total_ns_op","total_cpu_cores","lifecycle_cpu_ns","lifecycle_wall_ns","lifecycle_total_ns_op","errors"]}
    if r.get("correct"):
        row.update({k:r["config"][k] for k in ["keys","threads","payload","pipeline","wire_arity"]})
        for scope in ("client","server","total"):
            for m in ("rss_kib","pss_kib"):
                row[scope+"_"+m] = r["memory_peaks"][scope][m]
        for scope in ("client","server"):
            for name in ("first","last"):
                for m in ("rss_kib","pss_kib","lifetime_rss_peak_kib"):
                    row["_".join([scope,name,m])] = r[f"{scope}_{name}"][m]
        for role,tails in r["latency"].items():
            for m in ["samples","p95_ns","p99_ns","p999_ns"]:
                row[role+"_"+m] = tails[m]
    return row

def write(out, rows):
    fields=list(dict.fromkeys(k for row in rows for k in row))
    with out.open("w",newline="") as a:
        w=csv.DictWriter(a,fields)
        w.writeheader()
        w.writerows(rows)

def main():
    p=argparse.ArgumentParser()
    p.add_argument("campaign",type=Path)
    p.add_argument("result",type=Path)
    a=p.parse_args()
    rows=[flat(json.loads(line)) for line in (a.campaign/"rounds.jsonl").read_text().splitlines()]
    a.result.mkdir(exist_ok=True)
    write(a.result/"memory-rounds.csv",rows)
    groups=defaultdict(dict)
    arms=defaultdict(list)
    for e in rows:
        if not e["correct"]: continue
        groups[(e["case"],e["pass_name"],e["rep"])][e["arm"]]=e
        arms[(e["case"],e["pass_name"],e["arm"])].append(e)
    get_resource=["ops_per_s","total_ns_op","server_ns_op","client_ns_op","server_rss_kib","server_pss_kib","client_rss_kib","client_pss_kib","total_rss_kib","total_pss_kib","lifecycle_total_ns_op","total_cpu_cores"]
    get_tail=[f"{r}_{m}" for r in ("aggregate","read","write") for m in ("p95_ns","p99_ns","p999_ns")]
    app=["ops_per_s","total_ns_op","total_rss_kib","total_pss_kib","aggregate_p95_ns","aggregate_p99_ns","aggregate_p999_ns"]
    absolute=[]
    for (case, mode, arm),rr in arms.items():
        quant=[m for m in get_resource+get_tail if all(x.get(m) is not None for x in rr)]
        absolute.append(dict(case=case,mode=mode,arm=arm,n=len(rr),**{m:med(x[m] for x in rr) for m in quant},**{r+"_samples_min":min(x[r+"_samples"] for x in rr) for r in ("aggregate","read","write")}))
    write(a.result/"memory-medians.csv",absolute)
    paired=defaultdict(list)
    for (case,mode,rep),rr in groups.items():
        if "candidate" not in rr: continue
        for ref in ("legacy","redis","valkey"):
            if ref not in rr: continue
            for m in get_resource+get_tail:
                n,d=rr["candidate"].get(m),rr[ref].get(m)
                if n is not None and d: paired[(case,mode,ref,m)].append((rep,n/d))
    ratios=[]
    for (case,mode,ref,m),rs in paired.items():
        vals=[x[1] for x in rs];q=med(vals)
        high_is_good=m=="ops_per_s"
        metric_review=(q<.95 if high_is_good else q>(1.10 if m in get_tail else 1.05))
        ratios.append(dict(case=case,mode=mode,reference=ref,metric=m,qualified_pairs=len(vals),median=q,
           low=min(vals),high=max(vals),candidate_wins=sum((x>1 if high_is_good else x<1) for x in vals),
           reviews_threshold=(metric_review if len(vals)==5 else ""),by_rep=" ".join(f"{rep}:{v:.7f}" for rep,v in rs)))
    write(a.result/"memory-pairs.csv",ratios)
    fmt=lambda x,f=".3f":format(x,f) if x is not None else "insufficient"
    lines=[
        "# cnb-hom Memory RESP2", "",
        "Equal total guest CPU allowance and io-threads=1. Results reflect full local TCP deployments. Closed-loop request wall includes RESP encoding/decoding, client validation and scheduling. At pipeline32, timing is whole-batch completion; throughput and CPU divide by commands. Churn counts each GETDEL + TTL SET pair as one workload operation.", "",
        "Allocation and PSS are sampled peaks. The aggregate table preserves separate passes rather than attaching a measured tail to an untimed run. A tail is unavailable when any process in the group lacks 100,000 observations in its own population. Physical exclusivity and hidden quota ancestors are unverified.", ""
    ]
    for pass_name in ("throughput","latency"):
        lines.extend([f"## {pass_name} pass","",
            "| Workload | Arm | n | kops/s | CPU total / server / client μs/op | RSS total / server MiB | PSS total / server MiB | P95 / P99 / P99.9 μs | Aggregate samples min |",
            "|---|---|---:|---:|---:|---:|---:|---:|---:|"])
        for z in absolute:
            if z["mode"]!=pass_name: continue
            def triple(keys,denom):
                return " / ".join(fmt(z[m]/denom if m in z else None) for m in keys)
            q=triple(app[4:],1000) if pass_name=="latency" else "–"
            lines.append(f"| {z['case']} | {z['arm']} | {z['n']} | {z['ops_per_s']/1000:.3f} | {triple(['total_ns_op','server_ns_op','client_ns_op'],1000)} | {triple(['total_rss_kib','server_rss_kib'],1024)} | {triple(['total_pss_kib','server_pss_kib'],1024)} | {q} | {z['aggregate_samples_min']} |")
        lines.append("")
    lines += ["The full CSVs include role tails, per-repetition ratios and lifecycle CPU. Numerical guardrails apply independently to each qualified comparison; the ratios CSV leaves the flag blank for fewer than five qualified pairs.", ""]
    (a.result/"MEMORY_TABLES.md").write_text("\n".join(lines))

if __name__=="__main__":
    main()

