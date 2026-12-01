
#!/usr/bin/env python3
"""Report the inherited open-load stages in their original units and boundaries."""
import argparse,csv,hashlib,json,statistics
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument("campaign",type=Path)
p.add_argument("output",type=Path)
a=p.parse_args()
plan=a.campaign/"open-plan.json"
h=hashlib.sha256(plan.read_bytes()).hexdigest()
doc=json.loads(plan.read_text())
rows=[json.loads(s) for s in (a.campaign/"open-rounds.jsonl").read_text().splitlines()]
stages=["producer_lateness","user_fifo","encode","tcp_request_wall","due_to_reply"]
arms=["candidate","legacy","redis","valkey"]
def median(rr,m): return statistics.median(x[m] for x in rr)
def summary(vals): 
    if not vals: return "insufficient"
    return f"{statistics.median(vals):.3f} [{min(vals):.3f}, {max(vals):.3f}]"
columns=["rep","arm","sha256","plan_sha256","offered","completed","before_cutoff","dropped","drained","throughput","server_cpu_ns_op","client_cpu_ns_op","tcp_plus_generator_cpu_ns_op","lifecycle_cpu_ns","lifecycle_wall_ns","peak_rss_kib","peak_pss_kib","errors"]
columns += [f"{stage}_{metric}" for stage in stages for metric in ["count","p95","p99","p999"]]
data=[]
seen=set()
for r in rows:
    assert r["plan_sha256"]==h
    assert (r["rep"],r["arm"]) not in seen
    seen.add((r["rep"],r["arm"]))
    assert r["sha256"]==doc["programs"][r["arm"]]["sha256"]
    assert r["ordered_stages"]==stages
    assert r["offered"]==r["completed"]+r["dropped"] and r["errors"]==0
    assert r["completed"]==r["before_cutoff"]+r["drained"]
    assert r["commands_per_job"]==1
    r["throughput"]=r["completed"]*1e9/r["wall_ns"]
    for role in ["server","client"]:
        r[role+"_cpu_ns_op"]=r[role+"_cpu_ns"]/r["completed"]
    for stage,hist in zip(stages,r["latency_ns"],strict=True):
        assert hist["count"]==r["completed"]
        assert (hist["p999"] is not None)==(hist["count"]>=100000)
        for k,v in hist.items(): r[f"{stage}_{k}"]=v
    data.append({m:r[m] for m in columns})
with (a.output/"memory-open-rounds.csv").open("w",newline="") as o:
    wr=csv.DictWriter(o,columns)
    wr.writeheader()
    wr.writerows(data)
text=["# Short Memory open-load control","",
      "One predeclared rate of 60,000 read requests/s, 2.5 s per process, 150,000 offered per arm and repetition, 8,192 resident keys, 64 B values, two TCP workers, five paired repetitions. The inherited fc14d56a service-load independently offers work into a capacity-8,192 channel per worker. One fixed set of guest CPU IDs covers services plus workers, producer and sampler. The server uses one CPU. Same loopback RESP2 and full value oracle for all arms.","",
      "The FIFO interval starts just before the producer's try_send and ends immediately after the worker receives the admitted job. TCP starts before socket send and ends after decoded/validated reply. End-to-end runs from scheduled due time through that final reply. End-to-end is qualified only for observed completed jobs; the plan reports refused and drained requests. No internal service-stage timestamp is inferred.","",
      "The CPU measurement includes busy-spin pacing and all client worker threads. The diagnostic does not have the formal acceptance tool's strict pre-epoch CPU snapshot receipt. Lifecycle CPU includes the launcher/sampler and reaped children. CPU, tail and queue measurements from this short equal-offered-load run do not extend to service capacity or application SLOs.","",
      "| Arm | Completed and drops, min/max | After cutoff drained min/max | Throughput ops/s | Total / server / client CPU μs/op | RSS/PSS MiB |",
      "|---|---:|---:|---:|---:|---:|"]
for arm in arms:
    rr=[x for x in data if x["arm"]==arm]
    if not rr: continue
    fmt=lambda m:f"{min(x[m] for x in rr)}–{max(x[m] for x in rr)}"
    cpu=" / ".join(f"{median(rr,m)/1000:.3f}" for m in ["tcp_plus_generator_cpu_ns_op","server_cpu_ns_op","client_cpu_ns_op"])
    mem=" / ".join(f"{median(rr,m)/1024:.3f}" for m in ["peak_rss_kib","peak_pss_kib"])
    text.append(f"| {arm} | {fmt('completed')} / {fmt('dropped')} | {fmt('drained')} | {median(rr,'throughput'):.1f} | {cpu} | {mem} |")
text += ["","| Arm | Stage | P95 / P99 / P99.9 μs | Min samples |","|---|---|---:|---:|"]
for arm in arms:
    rr=[x for x in data if x["arm"]==arm]
    if not rr: continue
    for stage in stages:
        tails=" / ".join(f"{median(rr,f'{stage}_{m}')/1000:.3f}" if all(x[f"{stage}_{m}"] is not None for x in rr) else "insufficient" for m in ["p95","p99","p999"])
        text.append(f"| {arm} | {stage} | {tails} | {min(x[stage+'_count'] for x in rr)} |")
text += ["","| Qualified equal-work candidate/reference | Ratios median [range] | Pairs |","|---|---:|---:|"]
for ref in arms[1:]:
    for m in ("tcp_plus_generator_cpu_ns_op","user_fifo_p999","tcp_request_wall_p999","due_to_reply_p999"):
        vals=[]
        for rep in range(1,6):
            rr={x["arm"]:x for x in data if x["rep"]==rep}
            if not {"candidate",ref} <= rr.keys(): continue
            c,b=rr["candidate"],rr[ref]
            if c["dropped"] or b["dropped"] or c["completed"]!=b["completed"]: continue
            if c[m] is not None and b[m]: vals.append(c[m]/b[m])
        text.append(f"| {ref}, {m} | {summary(vals)} | {len(vals)} |")
(a.output/"MEMORY_OPEN.md").write_text("\n".join(text)+"\n")

