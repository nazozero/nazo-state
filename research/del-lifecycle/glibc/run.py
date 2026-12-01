#!/usr/bin/env python3
"""Same production ELF: default heap, passive observation, or one explicit trim."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import signal
import tempfile
import time

from common import binary_peer, t

N = 208192
MASK = 2**64-1
FIELDS = ["trim_return", "arena", "uordblks", "fordblks", "hblkhd", "keepcost", "observer_cpu_ns"]


def mix(x):
    x = ((x ^ (x >> 30)) * 0xbf58476d1ce4e5b9) & MASK
    x = ((x ^ (x >> 27)) * 0x94d049bb133111eb) & MASK
    return x ^ (x >> 31)


def data(i):
    key = b"nazo-key" + i.to_bytes(8,"little")
    state = mix(i ^ 0x5041594c4f414431)
    words = []
    for _ in range(8):
        state = (state + 0x9e3779b97f4a7c15) & MASK
        words.append(mix(state).to_bytes(8,"little"))
    words[0] = i.to_bytes(8,"little")
    words[-1] = bytes(8)
    return key,b"".join(words)


def smaps(pid):
    out = {}
    for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
        name,_,value = line.partition(":")
        if name in ("Rss","Pss","Pss_Anon","Private_Dirty","Anonymous","Swap"):
            out[name+"_kib"] = int(value.split()[0])
    out["sched_cpu_ns"] = int(Path(f"/proc/{pid}/schedstat").read_text().split()[0])
    return out


def observe(proc, log, phases, name, trim=False):
    if log is not None:
        before = len(log.read_text().splitlines())
        proc.send_signal(signal.SIGUSR1 if trim else signal.SIGUSR2)
        deadline = time.monotonic()+3
        while time.monotonic()<deadline:
            lines = log.read_text().splitlines()
            if len(lines)>before: break
            time.sleep(.002)
        else: raise RuntimeError("no allocator receipt")
        assert len(lines)==before+1
        alloc = dict(zip(FIELDS,map(int,lines[-1].split()),strict=True))
        assert (alloc["trim_return"] in (0,1)) if trim else alloc["trim_return"]==-1
    else: alloc={}
    start = time.process_time_ns()
    phases.append(dict(phase=name,**alloc,**smaps(proc.pid),smaps_reader_cpu_ns=time.process_time_ns()-start))


def fill(s,stream,packets):
    for i in range(0,len(packets),256):
        part=packets[i:i+256]
        s.sendall(b"".join(part))
        assert stream.read(5*len(part)) == b"+OK\r\n"*len(part)


def verify_absent(s,stream,keys):
    for i in range(0,len(keys),256):
        block=keys[i:i+256]
        s.sendall(b"".join(t.frame(b"GET",k) for k in block))
        assert stream.read(5*len(block))==b"$-1\r\n"*len(block)


def delete_range(peer, wire, lane, begin, end):
    s,r=peer
    for g in range(begin+lane,end,4):
        s.sendall(wire[g])
        assert r.readline()==b":2\r\n"


def run(arm, rep, keys, sets, deletes, so):
    phases=[]
    with t.timing_lock(), tempfile.TemporaryDirectory() as temporary:
        tmp=Path(temporary)
        log=tmp/"heap.log" if arm!="off" else None
        env={"LD_PRELOAD":str(so),"NAZO_LIFECYCLE_LOG":str(log)} if log else None
        with t.server("candidate","memory",tmp,env) as (port,proc):
            clients=[binary_peer(port) for _ in range(4)]
            peers=[(s,s.makefile("rb")) for s in clients]
            with ThreadPoolExecutor(max_workers=4) as workers:
                def delete(begin,end):
                    jobs=[workers.submit(delete_range,peers[n],deletes,n,begin,end) for n in range(4)]
                    for job in jobs: job.result()
                observe(proc,log,phases,"empty")
                fill(*peers[0],sets)
                observe(proc,log,phases,"prefill")
                delete(0,4096)
                observe(proc,log,phases,"after_warmup")
                delete(4096,54096)
                observe(proc,log,phases,"half")
                delete(54096,104096)
                observe(proc,log,phases,"empty_after_del")
                verify_absent(*peers[0],keys)
                observe(proc,log,phases,"after_full_nil_oracle")
                time.sleep(1)
                observe(proc,log,phases,"idle")
                observe(proc,log,phases,"post_control",arm=="trim")
                fill(*peers[0],sets)
                observe(proc,log,phases,"refilled")
                for idx in (0,N//2,N-1):
                    val=data(idx)[1]
                    peers[0][0].sendall(t.frame(b"GET",keys[idx]))
                    assert peers[0][1].readline()==b"$64\r\n" and peers[0][1].read(66)==val+b"\r\n"
                for s,r in peers: r.close();s.close()
                observe(proc,log,phases,"peers_closed")
            server_pid=proc.pid
        assert not Path(f"/proc/{server_pid}").exists()
    return dict(arm=arm,rep=rep,phases=phases,confirmed_double_del=104096,verified_nil=N,
                refill_set_replies=N,exited=True)


if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("--server",required=True,type=Path)
    p.add_argument("--probe",required=True,type=Path)
    p.add_argument("--out",required=True,type=Path)
    opt=p.parse_args()
    t.SERVERS["candidate"]=opt.server.resolve()
    available = sorted(os.sched_getaffinity(0))
    os.sched_setaffinity(0,set(available)-{t.CORE})
    keys=[];sets=[]
    for i in range(N):
        k,v=data(i);keys.append(k);sets.append(t.frame(b"SET",k,v))
    deletes=[t.frame(b"DEL",keys[i],keys[i+1]) for i in range(0,N,2)]
    plan=[["off","passive","trim"],["trim","off","passive"],["passive","trim","off"]]
    opt.out.mkdir(exist_ok=False)
    ident=dict(server_sha256=t.digest(opt.server),probe_sha256=t.digest(opt.probe),
               kernel=os.uname().release,guest_cpus=available,server_cpu=t.CORE,plan=plan,
               objects=N,size=64,group_warmup=4096,group_measured=100000)
    (opt.out/"plan.json").write_text(json.dumps(ident,indent=2)+"\n")
    for rep,order in enumerate(plan,1):
        for arm in order:
            row=run(arm,rep,keys,sets,deletes,opt.probe.resolve())
            (opt.out/f"{rep}-{arm}.json").write_text(json.dumps(row,indent=2)+"\n")
