#!/usr/bin/env python3
"""Separate parser-allocation and server call-count controls."""
import fcntl
import json
import os
from pathlib import Path
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time

BASE=Path("/work/pipe80")
sys.path.insert(0,str(BASE))
sys.path.insert(0,"/work/legacy/research/75-service")
from server_harness import frame,server
from network import SERVERS,sha

OUT=BASE/"out"
PROBE=BASE/"parser-probe"
INTERPOSER=BASE/"cost82.so"
NAMES=("read","write","recv","send","epoll_wait","epoll_add","epoll_mod","epoll_del","eventfd_read","eventfd_write","fdatasync")

def arms(rep,offset=0):
    return ["baseline","candidate"] if (rep+offset)%2 else ["candidate","baseline"]

def parse_rows(rep,mode,arm):
    proc=subprocess.run(["taskset","-c","4",str(PROBE),arm,mode],capture_output=True,check=True)
    assert not proc.stderr,proc.stderr
    v=json.loads(proc.stdout)
    assert v["arm"]==arm and v["ops"]==3_200_000 and v["alias_validation"]
    assert v["batch_samples"]==(100_000 if mode=="latency" else 0)
    assert all(v[k]==0 for k in ["allocator_calls","allocator_frees","allocator_reallocs","requested_allocator_bytes"])
    v["rep"]=rep
    v["observer"]=mode
    v["parser_elf_sha256"]=sha(PROBE)
    v["ops_per_s"]=v["ops"]*1e9/v["wall_ns"]
    v["cpu_ns_op"]=v["cpu_ns"]/v["ops"]
    return v

def count_rows(rep,depth,arm):
    count=8192
    val=bytes([59])*64
    with tempfile.TemporaryDirectory(prefix="pipe80-calls-") as temp:
        p=Path(temp)/"calls.bin"
        env=os.environ|{"LD_PRELOAD":str(INTERPOSER),"NAZO81_COST_FILE":str(p)}
        with server("nazo",str(SERVERS[arm]),4,limit=128,env=env) as (addr,proc):
            with socket.create_connection(addr,timeout=8) as sock,sock.makefile("rb") as inp:
                sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
                sock.sendall(frame(b"SET",b"binary\x00",val))
                assert inp.readline()==b"+OK\r\n"
                request=frame(b"GET",b"binary\x00")*depth
                response=(b"$64\r\n"+val+b"\r\n")*depth
                os.kill(proc.pid,signal.SIGUSR1)
                # Signals bound these call counts. Report scheduler-dependent counts,
                # and do not turn this into a no-observer benchmark.
                time.sleep(.005)
                for _ in range(count//depth):
                    sock.sendall(request)
                    assert inp.read(len(response))==response
                os.kill(proc.pid,signal.SIGUSR2)
                until=time.monotonic()+3
                while (not p.exists() or p.stat().st_size != 8*len(NAMES)) and time.monotonic()<until:
                    time.sleep(.001)
                actual=struct.unpack("=11Q",p.read_bytes())
    data=dict(zip(NAMES,actual,strict=True))
    assert data["recv"]+data["read"]>=count//depth and data["send"]+data["write"]>=count//depth
    return dict(arm=arm,rep=rep,depth=depth,commands=count,count=data,
        elf_sha256=sha(SERVERS[arm]),interposer_sha256=sha(INTERPOSER),
        full_wire_verified=True,signal_window_nonatomic=True)

def main():
    plan={"schema":"cli-crlf-parse-and-call-controls-v1","repetitions":6,
          "parse":{"ops":3_200_000,"warm_frames":32768,"batch":32,
                   "modes":["throughput","latency"],"image":sha(PROBE)},
          "syscalls":{"commands":8192,"depths":[1,32],"interposer":sha(INTERPOSER),
                     "server_elfs":{k:sha(v) for k,v in SERVERS.items()}},
          "sources":{str(p):sha(p) for p in [Path(__file__),BASE/"parser_probe.rs",BASE/"cost82.c"]}}
    with (OUT/"diag-plan.json").open("x") as f:
        print(json.dumps(plan,indent=2),file=f)
    pid=sha(OUT/"diag-plan.json")
    with open("/tmp/nazo-state-round5-timing.lock","a") as lock, (OUT/"parse.jsonl").open("x") as pars, (OUT/"calls.jsonl").open("x") as calls:
        for rep in range(1,7):
            for i,mode in enumerate(["throughput","latency"] if rep%2 else ["latency","throughput"]):
                for arm in arms(rep,i):
                    fcntl.flock(lock,fcntl.LOCK_EX)
                    try:
                        row=parse_rows(rep,mode,arm)
                    finally:
                        fcntl.flock(lock,fcntl.LOCK_UN)
                    print(json.dumps(row|{"plan_sha256":pid},separators=(",",":")),file=pars,flush=True)
            for i,depth in enumerate([1,32] if rep%2 else [32,1]):
                for arm in arms(rep,i):
                    fcntl.flock(lock,fcntl.LOCK_EX)
                    try:
                        row=count_rows(rep,depth,arm)
                    finally:
                        fcntl.flock(lock,fcntl.LOCK_UN)
                    print(json.dumps(row|{"plan_sha256":pid},separators=(",",":")),file=calls,flush=True)
    print("complete",24,24,flush=True)

if __name__=="__main__":
    main()

