#!/usr/bin/env python3
"""Reuse the actual S3/lane-screen driver and vary only the route at open."""
from collections import defaultdict
import importlib.util
import json
from pathlib import Path
import statistics

root = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("lane_screen", root.parent/"lane-screen.py")
screen = importlib.util.module_from_spec(spec)
spec.loader.exec_module(screen)
screen.root = root
screen.binary = root/"build/release/parallel-batched-bench"
screen.source = root/"source"
screen.out = root/"measure"
screen.cpus = [182,184,186,188,183,185,187,189]


def plan():
    cases = [
        ("four4k",4,1024,("plain","key","worker","kevy"),("throughput","latency"),3,False),
        ("one4k",1,512,("plain","key","worker","kevy"),("throughput","latency"),3,False),
        ("eight4k",8,512,("key","worker"),("throughput",),2,False),
        ("diag-four4k",4,1024,("key","worker"),("throughput",),3,True),
    ]
    rows=[]
    for cell,workers,budget,arms,phases,reps,diagnostic in cases:
        cores=screen.cpus if workers==8 else screen.cpus[:5]
        pinned=cores if workers==8 else cores[:4]
        for rep in range(reps):
            ordered_phases=phases if rep%2==0 else phases[::-1]
            for phase in ordered_phases:
                split=(rep+(phase=="latency"))%len(arms)
                for arm in arms[split:]+arms[:split]:
                    engine={"plain":"nazo","kevy":"kevy","key":"nazo_parallel","worker":"nazo_parallel"}[arm]
                    key=f"{cell}-{phase}-r{rep}-{arm}"
                    env=["NAZO_STUDY_WAL_ROUTE="+("worker" if arm=="worker" else "key")]
                    if diagnostic:
                        env.append("LD_PRELOAD="+str(root.parent/"probe.so"))
                    args=["taskset","-c",",".join(map(str,cores)),"env",*env,
                          str(screen.binary),"--engine",engine,"--threads",str(workers),
                          "--payload","4096","--work","changing_write","--pass",phase,
                          "--operations",str(budget),"--keys","512","--seed",str(0x72B1A000+rep),
                          "--shards","256","--directory",str(screen.out/"raw"/key/"db"),
                          "--stop-mode","fixed","--cpus",",".join(map(str,pinned))]
                    rows.append(dict(id=key,cell=cell,engine=engine,arm=arm,phase=phase,
                                     rep=rep,budget=budget,workers=workers,diagnostic=diagnostic,argv=args))
    return rows


screen.plan=plan
rows=screen.run()
groups=defaultdict(dict)
for row in rows:
    root_raw=screen.out/"raw"/row["id"]
    if row["diagnostic"]:
        v=json.loads((root_raw/"stdout").read_text())
        hits=[ln for ln in (root_raw/"stderr").read_text().splitlines() if ln.startswith("CNEXT_COUNTS ")]
        assert len(hits)==1
        d=json.loads(hits[0].split(" ",1)[1])
        assert d["errors"]==0 and d["fd_overflow"]==0
        row["diag"]=dict(sync_op=d["sync"]/v["operations"],sync_us=d["sync_ns_sum"]/d["sync"]/1000,
                        inflight=d["sync_ns_sum"]/v["cpu_window_wall_ns"],**d)
    for c in row["roles"].values():
        for boundary in ("api","request"):
            c[boundary]={k:v for k,v in c[boundary].items() if k in ("samples","count","p95_ns","p99_ns","p999_ns")}
    groups[row["cell"],row["phase"],row["rep"]][row["arm"]]=row

metrics=defaultdict(list)
for (cell,phase,rep), arms in groups.items():
    for arm,row in arms.items():
        if row["diagnostic"]:
            for k in ("sync_op","sync_us","inflight","sync_peak","sync_fd_distinct"):
                metrics[cell,arm,k].append(row["diag"][k])
        elif phase=="throughput":
            for k in ("ops_s","cpu_ns_op","rss_kib","pss_kib","lifecycle_wall_ns","lifecycle_cpu_ns","drain_fraction"):
                metrics[cell,arm,k].append(row[k])
        else:
            for k in ("p95_ns","p99_ns","p999_ns"):
                v=row["roles"]["write"]["api"][k]
                if v is not None:
                    metrics[cell,arm,k].append(v)
    for ref in ("plain","key","kevy"):
        if ref not in arms:
            continue
        for k in ("ops_s","cpu_ns_op") if phase=="throughput" else ("p95_ns","p99_ns"):
            a,b=(arms[name][k] if phase=="throughput" else arms[name]["roles"]["write"]["api"][k]
                 for name in ("worker",ref))
            metrics[cell,"worker/"+ref,k].append(a/b)

summary=defaultdict(lambda:defaultdict(dict))
for (cell,arm,metric), values in metrics.items():
    summary[cell][arm][metric]=dict(median=statistics.median(values),min=min(values),max=max(values),rounds=values)
frozen=screen.out/"plan.json"
receipt=json.loads(frozen.read_text())
receipt.pop("rows")
receipt.update(approved_scope_sha256=screen.sha(root/"PLAN.md"),prepared_at=(root/"prepared-at.txt").read_text().strip(),
               plan_sha256=screen.sha(frozen),runs=len(rows),probe_sha256=screen.sha(root.parent/"probe.so"),
               runner_sha256=screen.sha(Path(__file__)))
screen.save(screen.out/"worker-summary.json",dict(receipt=receipt,summary=summary))
(screen.out/"worker-rounds.jsonl").write_text("".join(json.dumps(row,separators=(",",":"))+"\n" for row in rows))

