#!/usr/bin/env python3
"""Measure real sparse routing and persistence lifecycle in fresh processes."""
import fcntl
import hashlib
import json
import os
from pathlib import Path
import resource
import statistics
import subprocess
import time
from collections import defaultdict

root=Path(__file__).resolve().parent
out=root/"extra"
out.mkdir()
binary={k:root/"build/release/examples"/k for k in ("sparse","lifecycle")}


def sha(path):
    with Path(path).open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


rows=[]
for rep in range(3):
    for arm in (("same","different") if rep%2==0 else ("different","same")):
        rows.append(dict(kind="sparse",rep=rep,arm=arm,seed=0x72BC0000+rep))
    seq=["plain","worker","kevy"]
    for arm in seq[rep:]+seq[:rep]:
        rows.append(dict(kind="lifecycle",rep=rep,arm=arm))
for r in rows:
    r["id"]=f'{r["kind"]}-r{r["rep"]}-{r["arm"]}'
    db=out/"raw"/r["id"]/"db"
    r["argv"]=["taskset","-c","182,184,186,188,183",str(binary[r["kind"]]),str(db),r["arm"]]
    if r["kind"]=="sparse":
        r["argv"].append(str(r["seed"]))
frozen=dict(rows=rows,elf={k:sha(v) for k,v in binary.items()},
    src={k:sha(root/"source/research/parallel-batched/examples"/f"{k}.rs") for k in binary},
    semantics=dict(sparse="two active callers with six live inactive callers; actual TLS routing observed",
                   lifecycle="512 keys held live; 3 cycles of 512 overwrites then checkpoint; 64 suffix writes; sequential quiescent save"),
    runner_sha256=sha(__file__))
plan=out/"plan.json"
plan.write_text(json.dumps(frozen,indent=2)+"\n")

with (out/"rounds.jsonl").open("x") as ledger, Path("/tmp/nazo-state-round5-timing.lock").open("a") as gate:
    for row in rows:
        dest=out/"raw"/row["id"]
        dest.mkdir(parents=True)
        child_env=dict(os.environ,NAZO_STUDY_WAL_ROUTE="worker")
        assert "LD_PRELOAD" not in child_env
        fcntl.flock(gate,fcntl.LOCK_EX)
        try:
            assert sha(binary[row["kind"]])==frozen["elf"][row["kind"]]
            r0=resource.getrusage(resource.RUSAGE_CHILDREN)
            start=time.monotonic_ns()
            with (dest/"stdout").open("xb") as stdout,(dest/"stderr").open("xb") as stderr:
                r=subprocess.run(row["argv"],env=child_env,stdout=stdout,stderr=stderr,timeout=180)
            elapsed=time.monotonic_ns()-start
            r1=resource.getrusage(resource.RUSAGE_CHILDREN)
            assert r.returncode==0,(row["id"],r.returncode,(dest/"stderr").read_text()[-1500:])
            value=json.loads((dest/"stdout").read_text())
            assert value["verified_keys"]==512
            rec={k:v for k,v in row.items() if k!="argv"}
            rec.update(result=value,total_wall_ns=elapsed,
                       total_cpu_ns=round((r1.ru_stime+r1.ru_utime-r0.ru_stime-r0.ru_utime)*1e9),
                       stdout_sha256=sha(dest/"stdout"),stderr_sha256=sha(dest/"stderr"))
            ledger.write(json.dumps(rec,separators=(",",":"))+"\n")
            ledger.flush()
            print(row["id"],flush=True)
        finally:
            fcntl.flock(gate,fcntl.LOCK_UN)
data=[json.loads(l) for l in (out/"rounds.jsonl").read_text().splitlines()]
metrics=defaultdict(list)
for r in data:
    d=r["result"]
    name=r["arm"]
    if r["kind"]=="sparse":
        for k in ("ops_s","cpu_ns_op"):
            metrics[name,k].append(d[k])
        continue
    for k in ("open","fill","reopen","close","verify","suffix"):
        for scope in ("cpu_ns","wall_ns"):
            metrics[name,f"{k}_{scope}"].append(d[k][scope])
    for scope in ("cpu_ns","wall_ns"):
        metrics[name,f"checkpoint_{scope}"].append(statistics.median(c["checkpoint"][scope] for c in d["cycles"]))
    for k in ("total_wall_ns","total_cpu_ns"):
        metrics[name,k].append(r[k])

values=defaultdict(dict)
for (arm,k),xs in metrics.items():
    values[arm][k]=dict(median=statistics.median(xs),min=min(xs),max=max(xs),rounds=xs)
frozen.pop("rows")
frozen["plan_sha256"]=sha(plan)
frozen["runs"]=len(data)
(out/"summary.json").write_text(json.dumps(dict(receipt=frozen,summary=values),indent=2)+"\n")

