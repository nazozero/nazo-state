#!/usr/bin/env python3
"""Fixed-rate Pipeline32 deployment control with exact first observed FIFO witnesses."""
import argparse
import bisect
import fcntl
import json
import os
from pathlib import Path
import platform
import resource
import signal
import subprocess
import sys
import time

import memory_panel as inherited

BASE=Path("/work")
OLD=BASE/"legacy/research/75-service"
sys.path.insert(0,str(OLD))
from server_harness import server

RATE=20_000
DURATION_MS=5_000
PIPE=32
OFFERED=RATE*DURATION_MS//1000
THRESHOLD_NS=500_000
SERVER_CPU=4
PRODUCER_CPU=5
WORKERS=[6,7,8,9]
OBS_CPU=9
LOADER=BASE/"build-open/release/service-load"
SERVERS={
    "candidate":BASE/"build-new/release/nazo-state-server",
    "legacy":BASE/"build-legacy/release/nazo-service-research",
}
sha=inherited.sha

FIELDS=("worker","tid","seq","due_ns","enqueue_ns","pop_ns","send_start_ns","done_ns")

def stages(event):
    w,tid,seq,due,enq,pop,sent,done=event
    return dict(zip(FIELDS,event))|{
        "generator_lateness_ns":enq-due,"fifo_ns":pop-enq,"encode_ns":sent-pop,
        "tcp_request_ns":done-sent,"end_to_end_ns":done-due}

def first_trace(path,n):
    records={w:[] for w in range(len(WORKERS))}
    with path.open() as f:
        for line in f:
            row=tuple(map(int,line.split("\t")))
            w,tid,seq,*stamps=row
            assert len(row)==8 and seq%len(WORKERS)==w and tid>0
            assert stamps==sorted(stamps)
            trace=records[w]
            if trace:
                assert trace[-1][1]==tid and trace[-1][2]<seq and trace[-1][7]<=row[5]
            trace.append(row)
    assert sum(map(len,records.values()))==n
    eligible=[(e[4],w,i) for w,es in records.items() for i,e in enumerate(es) if e[5]-e[4]>=THRESHOLD_NS]
    late=[e for es in records.values() for e in es if e[4]-e[3]>=THRESHOLD_NS]
    if not eligible:
        return {"status":"no FIFO wait reached threshold","windows_captured":n,
                "first_generator_late":stages(min(late,key=lambda e:e[3])) if late else None}
    enq,w,i=min(eligible)
    es=records[w]
    first=es[i]
    pops=[e[5] for e in es[:i]]
    outstanding_idx=bisect.bisect_right(pops,enq)-1
    active=es[outstanding_idx] if outstanding_idx>=0 and es[outstanding_idx][7]>enq else None
    classification="worker outside an active prior request when this job was offered"
    if active and active[6] <= enq:
        classification="previous same-worker request already in TCP/validation interval"
    elif active:
        classification="previous same-worker request in preparation before TCP interval"
    queued_earlier=sum(e[5]>enq for e in es[:i])
    return {
        "status":"observed","windows_captured":n,"queue_threshold_ns":THRESHOLD_NS,
        "first":stages(first),"previous_same_worker":stages(es[i-1]) if i else None,
        "queued_earlier_on_this_worker_at_enqueue":queued_earlier,
        "in_progress_at_enqueue":stages(active) if active else None,
        "classification":classification,
        "first_generator_late":stages(min(late,key=lambda e:e[3])) if late else None,
        "same_worker_pre_and_post":[stages(e) for e in es[max(0,i-2):min(len(es),i+3)]],
    }

def proc_mem(pid):
    try:
        vals={}
        for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
            if line.startswith(("Rss:","Pss:")):
                label,value,_=line.split()
                vals[label.lower()[:-1]+"_kib"]=int(value)
        return vals
    except (FileNotFoundError,ProcessLookupError):
        return None

def cpu():
    n=resource.getrusage(resource.RUSAGE_CHILDREN)
    return round((n.ru_utime+n.ru_stime)*1e9)

def operational(row,server_ticks):
    assert row["oracle_keys"]==8192 and row["offered"]==OFFERED
    assert row["completed"]+row["dropped"]==OFFERED
    assert row["commands_per_job"]==PIPE and row["errors"]==0
    assert row["before_cutoff"]<=row["completed"]
    assert row["ordered_stages"]==["producer_lateness","user_fifo","encode","tcp_request_wall","due_to_reply"]
    hist=dict(zip(row["ordered_stages"],row["latency_ns"],strict=True))
    for value in hist.values():
        assert value["count"]==row["completed"]
        assert (value["p999"] is not None)==(value["count"]>=100_000)
    assert row["completed"]>0
    row["commands"]=row["completed"]*PIPE
    row["ops_per_s"]=row["commands"]*1e9/row["wall_ns"]
    row["drained"]=row["completed"]-row["before_cutoff"]
    row["server_cpu_ns"]=round(row["server_ticks"]*1e9/server_ticks)
    row["total_ns_op"]=(row["server_cpu_ns"]+row["client_cpu_ns"])/row["commands"]
    row["stages"]=hist
    return row

def main():
    p=argparse.ArgumentParser()
    p.add_argument("--output",type=Path,required=True)
    a=p.parse_args()
    out=a.output
    assert {4,5,6,7,8,9} <= os.sched_getaffinity(0)
    os.sched_setaffinity(0,{OBS_CPU})
    out.mkdir()
    raw=out/"raw"
    raw.mkdir()
    jobs=[]
    for rep in range(1,6):
        for i,trace in enumerate([False,True] if rep%2 else [True,False]):
            for arm in (tuple(SERVERS) if (rep+i)%2 else reversed(SERVERS)):
                jobs.append({"rep":rep,"trace":trace,"arm":arm})
    plan=dict(schema="c-next-memory-open-p32-onset-v1",reps=5,rate_batches_s=RATE,
        duration_ms=DURATION_MS,pipeline=PIPE,offered_batches=OFFERED,threshold_ns=THRESHOLD_NS,
        keys=8192,value_size=4096,worker_fifo_capacity=8192,workers=WORKERS,
        producer=PRODUCER_CPU,server=SERVER_CPU,observer=OBS_CPU,
        source={"loader_base":"fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746",
                "candidate":"ce9613752e4dcde5eaca050302e612e53300a7e2",
                "loader":sha(BASE/"open-source/research/75-service/src/bin/service-load.rs"),
                "patch":sha(BASE/"patch_open_trace.py"),"driver":sha(Path(__file__)),
                "server_setup":sha(OLD/"server_harness.py")},
        binaries={k:sha(v) for k,v in SERVERS.items()}|{"loader":sha(LOADER)},
        site=platform.uname()._asdict(),jobs=jobs)
    receipt=out/"open-plan.json"
    receipt.write_text(json.dumps(plan,indent=2)+"\n")
    plan_id=sha(receipt)
    print("plan",plan_id,flush=True)
    with open("/tmp/nazo-state-round5-timing.lock","a") as lock,(out/"open-rounds.jsonl").open("x") as dst:
        for j in jobs:
            arm=j["arm"]
            tag=f"{arm}-r{j['rep']}-{'on' if j['trace'] else 'off'}"
            load_out,load_err,trace=(raw/(tag+suffix) for suffix in (".json",".log",".tsv"))
            entry=j|dict(plan_sha256=plan_id,server_elf_sha256=sha(SERVERS[arm]),loader_elf_sha256=sha(LOADER))
            try:
                assert entry["server_elf_sha256"]==plan["binaries"][arm]
                assert entry["loader_elf_sha256"]==plan["binaries"]["loader"]
                fcntl.flock(lock,fcntl.LOCK_EX)
                start=time.monotonic_ns()
                child_cpu=cpu()
                extra_cpu=time.process_time_ns()
                with server("nazo",str(SERVERS[arm]),SERVER_CPU,limit=128) as (addr,srv):
                    command=[str(LOADER),f"{addr[0]}:{addr[1]}",str(srv.pid),"pipe","4096",
                        str(RATE),str(DURATION_MS),str(PRODUCER_CPU),",".join(map(str,WORKERS)),
                        str(0x838000+j["rep"]),str(PIPE),str(trace) if j["trace"] else "-"]
                    entry["command"]=command
                    peak={}
                    with load_out.open("xb") as o,load_err.open("xb") as e,subprocess.Popen(command,stdout=o,stderr=e,start_new_session=True) as p:
                        while p.poll() is None:
                            for name,pid in [("client",p.pid),("server",srv.pid)]:
                                v=proc_mem(pid)
                                if not v:
                                    break
                                for key,n in v.items():
                                    k=name+"_"+key
                                    peak[k]=max(peak.get(k,0),n)
                                if name=="client": client=v
                            else:
                                for k in ["rss_kib","pss_kib"]:
                                    name="total_"+k
                                    peak[name]=max(peak.get(name,0),client[k]+v[k])
                            if (time.monotonic_ns()-start)>120e9:
                                os.killpg(p.pid,signal.SIGKILL)
                                p.wait()
                                raise TimeoutError(tag)
                            time.sleep(.1)
                        if p.returncode:
                            raise RuntimeError(f"client exit {p.returncode}: {load_err}")
                elapsed=time.monotonic_ns()-start
                total_cpu=cpu()-child_cpu+time.process_time_ns()-extra_cpu
                assert all(peak.get(f"{name}_{m}",0)>0 for name in ["server","client","total"] for m in ["rss_kib","pss_kib"])
                result=operational(json.loads(load_out.read_text()),os.sysconf("SC_CLK_TCK"))
                entry.update(result,peak=peak,lifecycle_ns=elapsed,lifecycle_cpu_ns=total_cpu,
                             stdout_sha256=sha(load_out),stderr_sha256=sha(load_err))
                if j["trace"]:
                    entry["witness"]=first_trace(trace,result["completed"])
                    entry["trace_sha256"]=sha(trace)
                print(tag,result["completed"],result["dropped"],flush=True)
            except BaseException as ex:
                entry["error"]=repr(ex)
                raise
            finally:
                fcntl.flock(lock,fcntl.LOCK_UN)
                print(json.dumps(entry,separators=(",",":")),file=dst,flush=True)
    print("complete",len(jobs),flush=True)

if __name__=="__main__": main()

