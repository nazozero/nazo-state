#!/usr/bin/env python3
"""Fixed-work service bytes study using Stage 83 setup, RESP client, and observer."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import resource
import shutil
import sys
import tempfile
import time

ROOT=Path(__file__).resolve().parent
OLD=ROOT.parent/"nazo-stage83-sync"
sys.path.insert(0,str(OLD))
import wire83 as old
from server_harness import server as nazo

STUDY=ROOT/"source/target/release/nazo-state-server"
FROZEN=old.BIN["candidate"]
ARMS={"vec":STUDY,"bytes":STUDY,"frozen-memory":FROZEN,"study-memory":STUDY}

def sha(p):
    return hashlib.file_digest(p.open("rb"),"sha256").hexdigest()

def keys(n):
    return [f"k{i:015d}".encode() for i in range(n)]

@contextmanager
def launch(arm, directory, path, sync):
    env=os.environ.copy()
    env.pop("NAZO_WIRE_BYTES",None)
    env.pop("LD_PRELOAD",None)
    if arm=="vec":
        env["NAZO_WIRE_BYTES"]="legacy"
    with nazo("nazo",ARMS.get(arm,FROZEN),old.CPUS[0],128,directory,sync,env,log_path=path) as result:
        yield result

def prepare():
    with old.lock():
        for size in (64,4096):
            p=ROOT/f"seed-{size}"
            p.mkdir()
            with launch("frozen",p,ROOT/f"seed-{size}.log",True) as (addr,_):
                old.prepare(addr,keys(1024),b"v"*size)

def plan_build(out):
    # Separate throughput and TCP observer passes for 4KiB Sync.
    # The 4KiB latency population is 1,536 acknowledgements per process.
    cells=[
        dict(mode="sync",work="replace",value=4096,clients=4,key_count=1024,depth=1,pass_name="throughput",ops=1536),
        dict(mode="sync",work="replace",value=4096,clients=4,key_count=1024,depth=1,pass_name="latency",ops=1536),
        dict(mode="sync",work="replace",value=64,clients=4,key_count=1024,depth=1,pass_name="latency",ops=1536),
        dict(mode="memory",work="get",value=64,clients=4,key_count=8192,depth=1,pass_name="latency",ops=131072),
        dict(mode="memory",work="replace",value=64,clients=4,key_count=1024,depth=1,pass_name="throughput",ops=65536),
    ]
    rows=[]
    for c,cell in enumerate(cells):
        arms=("vec","bytes") if cell["mode"]=="sync" else ("frozen-memory","study-memory")
        for rep in range(5):
            order=arms if (c+rep)%2==0 else arms[::-1]
            for slot,arm in enumerate(order):
                rows.append(dict(cell,cell=c,rep=rep,order=slot,arm=arm,id=f"{c}-{rep}-{arm}"))
    receipt=dict(schema="wire-bytes-v1",rows=rows,cpus=old.CPUS,wrapper_sha256=sha(Path(__file__)),
                 upstream_sha256=sha(OLD/"wire83.py"),tcp_harness_sha256=sha(old.STATIC/"server_harness.py"),
                 bins={a:dict(path=str(b),sha256=sha(b)) for a,b in ARMS.items()},
                 seed_sha256={str(n):sha(ROOT/f"seed-{n}"/"state.wal") for n in (64,4096)},
                 candidate_commit="ce9613752e4dcde5eaca050302e612e53300a7e2",
                 study_patch_sha256=sha(ROOT/"service-bytes-study.patch"),
                 study_lock_sha256=sha(ROOT/"source/Cargo.lock"),
                 frozen_lock_sha256=sha(OLD/"repo/Cargo.lock"),
                 preregistered_utc=time.strftime("%FT%TZ",time.gmtime()))
    with out.open("x") as f:
        json.dump(receipt,f,indent=2)
        f.write("\n")

def trial(row):
    sync=row["mode"]=="sync"
    arm=row["arm"]
    attempt=ROOT/"attempts"/row["id"]
    attempt.mkdir()
    ks=keys(row["key_count"])
    value=b"v"*row["value"]
    entered=time.monotonic_ns()
    before=resource.getrusage(resource.RUSAGE_CHILDREN)
    c0=time.process_time_ns()
    with tempfile.TemporaryDirectory(prefix=row["id"],dir=ROOT/"data") as td:
        data=Path(td)
        if sync:
            shutil.copytree(ROOT/f"seed-{row['value']}",data,dirs_exist_ok=True)
        with launch(arm,data,attempt/"server.log",sync) as (addr,srv):
            if not sync:
                old.prepare(addr,ks,value)
            stats,wanted=old.measure(addr,srv.pid,row,ks,value)
            old.verify(addr,ks,wanted)
        if sync:
            peer="vec" if arm=="bytes" else "bytes"
            with launch(peer,data,attempt/"reopen.log",True) as (addr,_):
                old.verify(addr,ks,wanted)
            stats["reopen_oracle_keys"]=len(ks)
            stats["reopened_by"]=peer
            stats["wal_bytes"]=(data/"state.wal").stat().st_size
    c1=time.process_time_ns()-c0
    last=resource.getrusage(resource.RUSAGE_CHILDREN)
    service=round((last.ru_stime+last.ru_utime-before.ru_stime-before.ru_utime)*1e9)
    return dict(stats,verification_keys=len(ks),lifecycle_service_cpu_ns=service,
                lifecycle_client_cpu_ns=c1,lifecycle_total_cpu_ns=service+c1,
                lifecycle_ns=time.monotonic_ns()-entered)

def run(plan,out):
    digest=sha(plan)
    reg=json.loads(plan.read_text())
    assert reg["wrapper_sha256"]==sha(Path(__file__))
    assert reg["upstream_sha256"]==sha(OLD/"wire83.py")
    assert reg["tcp_harness_sha256"]==sha(old.STATIC/"server_harness.py")
    assert reg["study_patch_sha256"]==sha(ROOT/"service-bytes-study.patch")
    for n,h in reg["seed_sha256"].items():
        assert sha(ROOT/f"seed-{n}"/"state.wal")==h
    os.sched_setaffinity(0,{old.CPUS[-1]})
    with out.open("x") as f:
        for spec in reg["rows"]:
            with old.lock():
                elf=sha(ARMS[spec["arm"]])
                assert elf==reg["bins"][spec["arm"]]["sha256"] and sha(plan)==digest
                result=dict(spec,plan_sha256=digest,elf_sha256=elf)
                try:
                    result.update(trial(spec))
                    result["status"]="recorded"
                except BaseException as e:
                    result.update(status="failed",failure=repr(e))
                print(json.dumps(result),file=f,flush=True)
                print(result["id"],result["status"],result.get("failure",""),flush=True)
                if result["status"]!="recorded":
                    raise RuntimeError(result["failure"])

if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("action",choices=("prepare","plan","run"))
    p.add_argument("--plan",type=Path)
    p.add_argument("--output",type=Path)
    a=p.parse_args()
    if a.action=="prepare":
        prepare()
    elif a.action=="plan":
        plan_build(a.plan)
    else:
        run(a.plan,a.output)

