"""Recompute paired ratios from each exact observer; supports plain and gzip receipts."""
import csv
import gzip
import json
from pathlib import Path
import statistics
import sys

root = Path(__file__).resolve().parent
writer = csv.writer(sys.stdout, lineterminator="\n")
writer.writerow(["panel", "work", "candidate", "reference", "observer", "metric", "pairs",
                 "candidate_median", "reference_median", "ratio_median", "ratio_min",
                 "ratio_max", "favorable", "paired_ratios"])


def rows(name):
    p = root / name / "rounds.jsonl"
    if not p.exists() and not Path(str(p)+".gz").exists():
        return []
    stream = p.open() if p.exists() else gzip.open(str(p)+".gz", "rt")
    with stream:
        return [json.loads(line) for line in stream]


def summarize(panel, observations, work, arms):
    for c, ref in arms:
        for workload, obs, metric in sorted(work):
            pairs = [(observations[workload,obs,metric,r,c], observations[workload,obs,metric,r,ref])
                     for r in range(6) if (workload,obs,metric,r,c) in observations
                     and (workload,obs,metric,r,ref) in observations]
            if not pairs or any(b == 0 for a,b in pairs):
                continue
            ratios = [a/b for a,b in pairs]
            wins = sum((a>b if metric=="ops_per_s" else a<b) for a,b in pairs)
            writer.writerow([panel,workload,c,ref,obs,metric,len(pairs),
                             *[round(statistics.median(x),6) for x in zip(*pairs)],
                             round(statistics.median(ratios),6),round(min(ratios),6),round(max(ratios),6),
                             wins," ".join(f"{v:.7f}" for v in ratios)])


for name in ("route","combined","indexed","cross","guard-corrected","alignment","combination"):
    data = rows(name)
    if not data:
        continue
    observations = {}
    work = set()
    for r in data:
        if "id" in r:
            op, nkeys, nrep, obs, *key = r["id"].split("-")
            cell,rep,arm = f"{op}-{nkeys}",int(nrep),"-".join(key)
            out = {"ops_per_s":r["n"]*1e9/r["wall_ns"],"cpu_ns_op":r["cpu_ns"]/r["n"]}
            if "tail_ns" in r:
                out.update(zip(("p95","p99","p999"),r["tail_ns"]))
            if "rss_pss_kib" in r:
                out.update(zip(("rss_kib","pss_kib"),r["rss_pss_kib"]))
            if obs=="allocation":
                out = {"alloc_op":r["allocations"][0]/r["n"],"requested_bytes_op":r["allocations"][3]/r["n"]}
        else:
            if name == "alignment":
                cell,rep,obs,arm = f"read-{r['keys']}-{r['threads']}",r["rep"],r["mode"],r["align"]
            else:
                cell,rep,obs,arm = "-".join(map(str,r["case"])),r["repeat"],r["observer"],r["arm"]
            out = {"ops_per_s":r["operations_per_second"],"cpu_ns_op":r["total_cpu_ns_per_operation"],
                   **{k:r["client_sampled_peak"][k] for k in ("rss_kib","pss_kib")}}
            for label in ("latency","read_latency","write_latency"):
                if label in r:
                    for pct in ("p95","p99","p999"):
                        val=r[label][pct+"_ns"]
                        if val is not None:
                            out[("" if label=="latency" else label.removesuffix("latency"))+pct] = val
        for k,v in out.items():
            work.add((cell,obs,k))
            assert (cell,obs,k,rep,arm) not in observations
            observations[cell,obs,k,rep,arm]=v
    comparisons = {"cross":[("indexed-dynamic","f85-dynamic"),("indexed-dynamic","indexed-static")],
                   "guard-corrected":[("guard","base")],"alignment":[("64","stock")],
                   "combination":[("final1","base"),("final1","kevy")]}.get(name,[(name,"base")])
    summarize(name,observations,work,comparisons)
