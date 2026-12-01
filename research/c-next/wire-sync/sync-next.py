#!/usr/bin/env python3
"""Controlled Sync I/O counts and same-ELF receive ablation."""
import argparse
from collections import Counter
from contextlib import contextmanager
import hashlib
import json
import math
import mmap
import os
from pathlib import Path
import resource
import shutil
import struct
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parent
OLD = ROOT.parent / "nazo-stage83-sync"
sys.path.insert(0, str(OLD))
import wire83 as old

KINDS = ("wal_write", "wal_writev", "wal_sync", "recv", "send", "epoll", "wal_pwrite")
CAP = 24000
HEADER = 32 + 32 * len(KINDS)
PROBE = ROOT / "probe.so"
STUDY = ROOT / "source/target/release/nazo-state-server"
FROZEN = dict(old.BIN)
old.BIN.update(reuse=STUDY, zero=STUDY)

def elapsed_summary(values):
    return {str(p): sorted(values)[math.ceil(len(values)*p)-1]
            for p in (.5, .95, .99, .999)} if values else {}

def command_sha(p):
    return hashlib.file_digest(p.open("rb"),"sha256").hexdigest()

@contextmanager
def env_patch(**values):
    saved = {k: os.environ.get(k) for k in values}
    try:
        for key, value in values.items():
            if value is None:
                os.environ.pop(key,None)
            else:
                os.environ[key] = str(value)
        yield
    finally:
        for key, value in saved.items():
            if value is None:
                os.environ.pop(key,None)
            else:
                os.environ[key] = value

@contextmanager
def server(arm, data, log, receipt=None):
    # Reuse the exact original Stage83 server setup and config readback.
    label = arm
    if arm in ("reuse","zero"):
        label = "candidate"
        old.BIN[label] = STUDY
    try:
        with env_patch(
            LD_PRELOAD=PROBE if receipt else None,
            NAZO_SYNC_DIAGNOSTIC=receipt,
            NAZO_SYNC_RX="uninit" if arm=="reuse" else None,
        ):
            with old.server(label,data,log) as proc:
                yield proc
    finally:
        old.BIN["candidate"] = FROZEN["candidate"]

@contextmanager
def receipt_file(name):
    with name.open("x+b") as f:
        f.truncate(HEADER + CAP*40)
        with mmap.mmap(f.fileno(),0) as memory:
            yield memory

def wal_fd(pid):
    selected = []
    for link in (Path("/proc")/str(pid)/"fd").iterdir():
        try:
            dest = os.readlink(link)
        except FileNotFoundError:
            continue
        if dest.endswith("state.wal") or dest.endswith(".incr.aof"):
            selected.append(int(link.name))
    if len(selected)!=1:
        raise RuntimeError(f"expected one append fd, got {selected}")
    return selected[0]

def begin(m, fd, trace=False):
    struct.pack_into("=QQQQ", m, 0, 1,fd,int(trace),0)

def stop(m):
    struct.pack_into("=Q", m, 0, 0)
    data = {}
    for i,n in enumerate(KINDS):
        data[n] = dict(zip(("calls","bytes","fail","wall_ns"),
                           struct.unpack_from("=QQQQ",m,32+i*32)))
    return data

def trace_read(addr,m,fd, keys, value, batches):
    indexes=[(i*19)%128 for i in range(62)]
    frames=[old.read_reply(keys[i],value) if i%2==0 else
            (old.frame(b'GET',keys[i]),b'$-1\r\n') for i in indexes]
    txn=old.groups(frames,32)
    now=time.monotonic_ns
    samples=[]
    with old.connection(addr) as s, s.makefile("rb") as r:
        for i in range(128):
            old.exchange(s,r,txn[i % len(txn)])
        begin(m,fd,True)
        for i in range(batches):
            req,exp=txn[i%len(txn)]
            start=now()
            s.sendall(req)
            sent=now()
            actual=r.read(len(exp))
            done=now()
            assert actual==exp
            samples.append((start,sent,done,len(req),len(exp)))
        counts=stop(m)
        count=struct.unpack_from("=Q",m,24)[0]
        assert count<CAP,count
    records=[struct.unpack_from("=QQQQQ",m,HEADER+i*40) for i in range(count)]
    events=sorted((z for z in records if z[3]),key=lambda z:z[3])
    at=0
    matched=[]
    unmatched=Counter()
    for i,(before,sent,done,req,resp) in enumerate(samples):
        active=[]
        while at<len(events) and events[at][3]<=done:
            if events[at][3]>=before:
                active.append(events[at])
            at+=1
        reads=[z for z in active if KINDS[z[0]]=="recv" and z[4]<1<<63 and z[4]>0]
        sends=[z for z in active if KINDS[z[0]]=="send" and z[4]<1<<63 and z[4]>0]
        ready=[z for z in active if KINDS[z[0]]=="epoll" and z[4]<1<<63 and z[4]>0]
        if len(reads)!=1 or len(sends)!=1 or len(ready)!=1:
            unmatched["not_1_recv_1_send_1_ready"]+=1
            continue
        rx, tx, ep=reads[0],sends[0],ready[0]
        if rx[4]!=req or tx[4]!=resp or not before<=ep[3]<=rx[2]<=rx[3]<=tx[2]<=tx[3]<=done:
            unmatched["bytes_or_order"]+=1
            continue
        d=dict(index=i,send_enter_ns=before,send_exit_ns=sent,
               client_send_to_epoll_ready_ns=ep[3]-before, epoll_to_recv_ns=rx[2]-ep[3],
               recv_ns=rx[3]-rx[2], recv_to_send_ns=tx[2]-rx[3],send_ns=tx[3]-tx[2],
               send_to_client_reply_ns=done-tx[3],rtt_ns=done-before)
        matched.append(d)
    cover=len(matched)/batches
    timing=[s[2]-s[0] for s in samples]
    desc={k:elapsed_summary([x[k] for x in matched])
          for k in ("client_send_to_epoll_ready_ns","epoll_to_recv_ns","recv_ns","recv_to_send_ns",
                    "send_ns","send_to_client_reply_ns","rtt_ns")}
    top=sorted(matched,key=lambda x:x["rtt_ns"],reverse=True)[:12]
    # Fixed work on one closed-loop connection has no observable admission queue.
    # Individual maxima flag the first measured segment, not scheduler causality.
    return dict(completed=batches,trace_matched=len(matched),match_rate=cover,unmatched=unmatched,
                diagnostic_only="4,096 samples; phase timing interventions; no P99.9 gate",
                samples=batches, unqualified_rtt=elapsed_summary(timing),matched_stages=desc,
                top_12_matched=top,syscalls=counts)

def study_plan(which):
    if which=="count":
        cells=[dict(clients=n, value=4096, key_count=1024, work="replace",depth=1,
                    pass_name="throughput",ops=768) for n in (1,4)]
        arms=("candidate","redis","valkey")
        reps=3
    elif which=="trace":
        cells=[dict(clients=1, value=1, key_count=128, work="get",depth=32,
                    pass_name="trace",ops=131072)]
        arms=("baseline","candidate")
        reps=3
    else:
        cells=[
            dict(clients=1,value=1,key_count=128,work="get",depth=32,pass_name="throughput",ops=524288),
            dict(clients=1,value=1,key_count=128,work="get",depth=32,pass_name="latency",ops=3200000),
            dict(clients=1,value=64,key_count=8192,work="get",depth=1,pass_name="throughput",ops=131072),
            dict(clients=4,value=64,key_count=8192,work="get",depth=1,pass_name="latency",ops=131072),
            dict(clients=4,value=4096,key_count=8192,work="get",depth=1,pass_name="latency",ops=131072),
        ]
        arms=("zero","reuse")
        reps=5
    rows=[]
    for c,cell in enumerate(cells):
        for r in range(reps):
            offset=(c+r)%len(arms)
            for pos,a in enumerate(arms[offset:]+arms[:offset]):
                rows.append(dict(cell, cell=c,rep=r,arm=a,order=pos,id=f"{which}-{c}-{r}-{a}"))
    bins={k:dict(path=str(old.BIN[k]),sha256=command_sha(old.BIN[k])) for k in arms}
    return dict(which=which,rows=rows,bins=bins,wrapper=command_sha(Path(__file__)),
                upstream_wrapper=command_sha(OLD/"wire83.py"),probe_sha256=command_sha(PROBE),
                frozen_candidate="ce9613752e4dcde5eaca050302e612e53300a7e2",
                cpus=old.CPUS,candidate_patch_sha256=command_sha(ROOT/"receive-study.patch"),
                pre_registered_utc=time.strftime("%FT%TZ",time.gmtime()))

def keys_for(row):
    if row["key_count"]==128:
        return [f"k{i:03d}".encode() for i in range(128)]
    return [f"k{i:015d}".encode() for i in range(row["key_count"])]

def seed_for(row):
    if row["pass_name"]=="trace":
        return None
    arm= row["arm"] if row["arm"] in FROZEN else "candidate"
    n=64 if row["key_count"]==128 else row["key_count"]
    return OLD/"preseed"/f"{arm}-{n}-{row['value']}"

def run_row(row,which,attempt):
    arm=row["arm"]
    keys=keys_for(row)
    val=b"v"*row["value"]
    write=row["work"]=="replace"
    attempt.mkdir()
    ptr=attempt/"diagnostic"
    start=time.perf_counter_ns()
    ci=time.process_time_ns()
    ru=resource.getrusage(resource.RUSAGE_CHILDREN)
    with tempfile.TemporaryDirectory(prefix=row["id"],dir=ROOT/"data") as td:
        data=Path(td)
        if which=="ablate":
            seed=seed_for(row)
            shutil.copytree(seed,data,dirs_exist_ok=True)
        if which=="ablate":
            with server(arm,data,attempt/"server.log") as (addr,p,conf,argv):
                stats,expected=old.measure(addr,p.pid,row,keys,val)
                good=keys if len(keys)!=128 else keys[::2]
                old.verify(addr,good,expected)
        else:
            with receipt_file(ptr) as trace:
                with server(arm,data,attempt/"server.log",ptr) as (addr,p,conf,argv):
                    # Preserve F's alternating hit/miss wire trace.
                    old.prepare(addr,keys[::2] if which=="trace" else keys,val)
                    fd=wal_fd(p.pid)
                    if which=="trace":
                        stats=trace_read(addr,trace,fd,keys,val,row["ops"]//row["depth"])
                        old.verify(addr,keys[::2],dict.fromkeys(keys,val))
                    else:
                        begin(trace,fd)
                        stats,expected=old.measure(addr,p.pid,row,keys,val)
                        stats["syscalls"]=stop(trace)
                        old.verify(addr,keys,expected)
                if write:
                    with server(arm,data,attempt/"reopen.log") as (addr,p,_,_):
                        old.verify(addr,keys,expected)
                    stats["reopen_oracle_keys"]=len(keys)
        disk=sum(p.stat().st_size for p in data.rglob("*") if p.is_file())
    rd=resource.getrusage(resource.RUSAGE_CHILDREN)
    client=time.process_time_ns()-ci
    svc=round((rd.ru_utime+rd.ru_stime-ru.ru_utime-ru.ru_stime)*1e9)
    return dict(stats,config=conf,argv=argv,validated=True,errors=0,disk_bytes=disk,
                lifecycle_wall_ns=time.perf_counter_ns()-start,lifecycle_service_cpu_ns=svc,
                lifecycle_client_cpu_ns=client,lifecycle_total_cpu_ns=client+svc)

def run(plan, output):
    whole=command_sha(plan)
    reg=json.loads(plan.read_text())
    assert reg["wrapper"]==command_sha(Path(__file__))
    assert reg["probe_sha256"]==command_sha(PROBE)
    assert reg["upstream_wrapper"]==command_sha(OLD/"wire83.py")
    os.sched_setaffinity(0,{old.CPUS[-1]})
    with output.open("x") as csv:
        for r in reg["rows"]:
            with old.lock():
                identity=command_sha(Path(reg["bins"][r["arm"]]["path"]))
                assert identity==reg["bins"][r["arm"]]["sha256"]
                assert whole==command_sha(plan)
                v=dict(r,which=reg["which"],elf_sha256=identity,plan_sha256=whole)
                try:
                    v.update(run_row(r,reg["which"],ROOT/"attempts"/r["id"]))
                    v["status"]="recorded"
                except BaseException as e:
                    v.update(status="failed",failure=repr(e))
                print(json.dumps(v),file=csv,flush=True)
                print(r["id"],v["status"],v.get("failure", ""),flush=True)
                if v["status"]!="recorded":
                    raise RuntimeError(v["failure"])

if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("action", choices=("plan","run"))
    parser.add_argument("--which", choices=("count","trace","ablate"))
    parser.add_argument("--plan",required=True,type=Path)
    parser.add_argument("--output",type=Path)
    args=parser.parse_args()
    if args.action=="plan":
        with args.plan.open("x") as f:
            json.dump(study_plan(args.which),f,indent=2)
            f.write("\n")
    else:
        run(args.plan,args.output)

