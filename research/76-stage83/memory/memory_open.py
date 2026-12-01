
#!/usr/bin/env python3
"""Quick actual-producer/FIFO control using the frozen fc14d56a service-load."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import resource
import sys
import time
from types import SimpleNamespace

ROOT=Path(__file__).resolve().parent
OLD=ROOT/"legacy/research/75-service"
sys.path[:0]=[str(OLD),str(OLD.parent/"75-direct-replacement")]
from bench76 import open_load
from server_harness import server

ALLOW={95,96,98,100,102}
SERVER=95
PRODUCER=96
WORKERS=[98,100]
DURATION=2500
RATE=60000
KEYS=8192
ORDER=((0,1,3,2),(1,2,0,3),(2,3,1,0),(3,0,2,1),(3,2,1,0))
def sha(p):
    with p.open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()
def cpu(x):
    return round((x.ru_utime+x.ru_stime)*1e9)
def ret(path, data):
    with path.open("x") as w:
        print(json.dumps(data,indent=2),file=w)

def main():
    cli=argparse.ArgumentParser()
    cli.add_argument("--output",type=Path,required=True)
    opt=cli.parse_args()
    directory=opt.output.resolve()
    directory.mkdir()
    arms={"candidate":(ROOT/"build-new/release/nazo-state-server","nazo"),
        "legacy":(ROOT/"build-old/release/nazo-service-research","nazo"),
        "redis":(ROOT/"refs-good/redis-source/src/redis-server","redis"),
        "valkey":(ROOT/"refs-good/valkey-source/src/valkey-server","valkey")
    }
    args=SimpleNamespace(load=ROOT/"build-old/release/service-load",producer=PRODUCER,cores=WORKERS)
    assert ALLOW <= os.sched_getaffinity(0)
    # The orchestration and memory sampler do not take a service/worker CPU.
    os.sched_setaffinity(0,{102})
    # Workers explicitly repin within ALLOW, loader first explicitly pins the producer.
    plan=dict(source_commit="fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746", read_only=True, keys=KEYS,
            rate=RATE, duration_ms=DURATION, value_bytes=64, total_cpus=sorted(ALLOW),server_cpu=SERVER,
            producer_cpu=PRODUCER, worker_cpus=WORKERS, controller_cpu=102,reps=5,orders=ORDER,programs={
                k:{"path":str(p),"sha256":sha(p),"launch_as":kind} for k,(p,kind) in arms.items()},
            load_exe=str(args.load),load_elf_sha256=sha(args.load), dependencies={
                str(p.relative_to(ROOT)):sha(p) for p in [Path(__file__).resolve(),OLD/"bench76.py",OLD.parent/"75-direct-replacement/panel75.py",OLD/"server_harness.py",OLD/"src/bin/service-load.rs",OLD/"Cargo.lock"]},
            contract="Memory, loopback RESP2, independent producer spinning to scheduled due timestamps, bounded user FIFO and two independent TCP workers, no scheduled rate adaptation"
    )
    ret(directory/"open-plan.json",plan)
    ident=sha(directory/"open-plan.json")
    with open("/tmp/nazo-state-round5-timing.lock","a") as lock,(directory/"open-rounds.jsonl").open("x") as out:
        for rep,order in enumerate(ORDER,1):
            for slot in order:
                arm=tuple(arms)[slot]
                exe,kind=arms[arm]
                fcntl.flock(lock,fcntl.LOCK_EX)
                p0=time.process_time_ns()
                c0=cpu(resource.getrusage(resource.RUSAGE_CHILDREN))
                begin=time.monotonic_ns()
                try:
                    with server(kind,str(exe),SERVER,limit=512) as (addr,process):
                        row=open_load(args,arm,"read",64,RATE,DURATION,0x836000+rep,addr,process.pid)
                    shutdown=time.monotonic_ns()-begin
                    lifecycle_cpu_ns=time.process_time_ns()-p0+cpu(resource.getrusage(resource.RUSAGE_CHILDREN))-c0
                    assert sha(exe)==plan["programs"][arm]["sha256"]
                    assert sha(args.load)==plan["load_elf_sha256"]
                    assert row["oracle_keys"]==KEYS and row["offered"]==RATE*DURATION//1000
                    assert row["offered"]==row["completed"]+row["dropped"] and row["errors"]==0
                    assert row["before_cutoff"]<=row["completed"]
                    assert all(s["count"]==row["completed"] and (s["p999"] is not None)==(s["count"]>=100000) for s in row["latency_ns"])
                    s_ns=round(row["server_ticks"]*1e9/os.sysconf("SC_CLK_TCK"))
                    row.update(arm=arm,rep=rep,sha256=sha(exe),plan_sha256=ident,
                               drained=row["completed"]-row["before_cutoff"],server_cpu_ns=s_ns,
                               lifecycle_cpu_ns=lifecycle_cpu_ns,lifecycle_wall_ns=shutdown,
                               controller_in_lifecycle_cpu=True)
                    row["tcp_plus_generator_cpu_ns_op"]=(s_ns+row["client_cpu_ns"])/row["completed"]
                    print(json.dumps(row,separators=(",",":")),file=out,flush=True)
                    print(arm,rep,row["completed"],row["dropped"],row["drained"],flush=True)
                except Exception as e:
                    print(json.dumps(dict(arm=arm,rep=rep,sha256=sha(exe),plan_sha256=ident,error=repr(e))),file=out,flush=True)
                    raise
                finally:
                    fcntl.flock(lock,fcntl.LOCK_UN)
if __name__=="__main__":
    main()

