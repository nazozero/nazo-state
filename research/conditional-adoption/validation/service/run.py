"""Compare RESP peers. Validates every reply and every final key (including reopen)."""
import argparse
import contextlib
import csv
import ctypes
import fcntl
import itertools
import json
import os
from pathlib import Path
import select
import socket
import subprocess
import sys
import tempfile
import time

p=argparse.ArgumentParser()
for k in ["client","baseline","candidate","storage"]:p.add_argument(k)
p.add_argument("--rounds",type=int,default=6)
p.add_argument("--long",action="store_true",help="10x Memory, 3x Write; keep WAL within local disk budget")
p.add_argument("--server-cpus",help="optional Linux taskset CPU list")
p.add_argument("--client-cpus",help="optional Linux taskset CPU list")
p.add_argument("--sync-rounds",type=int,default=3)
p.add_argument("--sync-factor",type=int,default=1,help="multiply Sync samples per process")
p.add_argument("--cases",default="memory:1,memory:16,write:1,write:16,sync:1,sync:16")
args=p.parse_args()
libc=ctypes.CDLL(None)
def clock(pid):
    cid=ctypes.c_int()
    err=libc.clock_getcpuclockid(pid,ctypes.byref(cid))
    if err:raise OSError(err,"getprocessclock")
    return time.clock_gettime_ns(cid.value)
def line(proc):
    if not select.select([proc.stdout],[],[],max(30, 30 * args.sync_factor))[0]:raise TimeoutError("child did not respond")
    result=proc.stdout.readline().strip()
    if not result:raise RuntimeError(f"child exited {proc.poll()}")
    return result
@contextlib.contextmanager
def service(bin,mode,path):
    cmd=[bin,"127.0.0.1:0","12"]
    if mode!="memory":cmd += [path,mode]
    env=os.environ.copy();env.pop("NAZO_NETWORK_IO",None)
    if args.server_cpus:cmd=["taskset","-c",args.server_cpus,*cmd]
    proc=subprocess.Popen(cmd,stdout=subprocess.PIPE,text=True,env=env)
    try:yield proc,line(proc)
    finally:
        proc.terminate()
        try:proc.wait(timeout=4)
        except subprocess.TimeoutExpired:proc.kill();proc.wait()
def frame(*parts):
    return b'*%d\r\n'%len(parts)+b''.join(b'$%d\r\n'%len(x)+x+b'\r\n' for x in parts)
def bulk(x):return b'$%d\r\n'%len(x)+x+b'\r\n'
def exchanges(addr,pairs):
    with socket.create_connection(("127.0.0.1",int(addr.split(':')[1])),5) as s:
        s.settimeout(10)
        for req,expected in pairs:
            s.sendall(req); result=b''
            while len(result)<len(expected):
                r=s.recv(len(expected)-len(result))
                if not r:raise EOFError("reply ended early")
                result+=r
            assert result==expected,(result,expected)
def probe(server,addr,depth,cycles):
    cmd=[args.client,addr,"4",str(depth),str(cycles)]
    if args.client_cpus:cmd=["taskset","-c",args.client_cpus,*cmd]
    proc=subprocess.Popen(cmd,stdout=subprocess.PIPE,stdin=subprocess.PIPE,text=True)
    try:
        assert line(proc)=="ready"
        before=clock(server.pid)
        proc.stdin.write("\n");proc.stdin.flush()
        assert line(proc)=="done"
        cpu=clock(server.pid)-before
        proc.stdin.write("\n");proc.stdin.flush()
        result=json.loads(line(proc))
        assert proc.wait(timeout=8)==0
        return result,cpu
    finally:
        if proc.poll() is None:proc.kill();proc.wait()
def expected_tail(depth,cycles):
    yield frame(b"GET",b"k"),bulk(b'v'*64)
    for c in range(4):
        for slot in range(depth):
            last=next(i for i in range(cycles-1,cycles-11,-1) if (i*depth+slot)%5==0)
            key=f"writer:{c}:{slot}".encode()
            yield frame(b"GET",key),bulk(bytes([ord('a')+(last%2)])*64)
def run(binary,mode,depth,iters,sd):
    with service(binary,mode,sd) as (srv,addr):
        exchanges(addr,[(frame(b"SET",b"k",b'v'*64),b'+OK\r\n')])
        probe(srv,addr,depth,50)
        out,cpu=probe(srv,addr,depth,iters)
        assert out["count"]==4*depth*iters and out["samples"]==4*iters
        exchanges(addr,expected_tail(depth,iters))
    if mode!="memory":
        with service(binary,mode,sd) as (_,addr):exchanges(addr,expected_tail(depth,iters))
    return out,cpu
w=csv.writer(sys.stdout,lineterminator="\n")
w.writerow("round,mode,depth,arm,commands,samples,wall_ns,p99_pipeline_ns,server_cpu_ns".split(","))
modes=["memory","write","sync"]
sizes={"memory":{1:3000,16:1000},"write":{1:3000,16:1000},"sync":{1:600,16:220}}
cases=[(m,int(d)) for m,d in (x.split(":") for x in args.cases.split(","))]
orders=list(itertools.permutations(["base","candidate","aa"]))
for r in range(args.rounds):
    for j,(m,d) in enumerate(cases[r%len(cases):]+cases[:r%len(cases)]):
        if m=="sync" and r>=args.sync_rounds:continue
        with open("/tmp/nma-bench.lock","a") as lock:
            fcntl.flock(lock,fcntl.LOCK_EX)
            for arm in orders[(r+cases.index((m,d)))%6]:
                with tempfile.TemporaryDirectory(dir=args.storage) as bd:
                    out,cpu=run(args.candidate if arm=="candidate" else args.baseline,m,d,sizes[m][d]*(args.sync_factor if m=="sync" else 1)*({"memory":10,"write":3,"sync":1}[m] if args.long else 1),bd)
                w.writerow([r+1,m,d,arm,out["count"],out["samples"],out["wall_ns"],out["p99_ns"],cpu]);sys.stdout.flush()
