#!/usr/bin/env python3
"""Isolate append growth, extent reservation, written extents and address reuse.

No database protocol. Closed loop, 1 caller, same 152 bytes and fdatasync for
every write. Pre-initialization is recorded explicitly, including one sync.
"""
import argparse
import fcntl
import hashlib
import itertools
import json
import os
import random
import tempfile
import time
from pathlib import Path
from record_control import align, clock, elapsed, pread_at, q, space, write_at

def trial(root, mode, n, seed):
    width = 152
    stride = align(width)
    payloads = [hashlib.shake_128(i.to_bytes(8,"little")).digest(width) for i in range(n)]
    rng = random.Random(seed)
    offsets = [(rng.randrange(128) if mode=="hot" else i)*stride for i in range(n)]
    with tempfile.TemporaryDirectory(dir=root) as d:
        fd = os.open(Path(d)/"data",os.O_RDWR|os.O_CREAT|os.O_EXCL,0o600)
        start = clock()
        setup_bytes=0
        if mode=="reserve":
            os.posix_fallocate(fd,0,n*stride)
        if mode in ("initialized","hot"):
            block = bytes(64*stride)
            for pos in range(0,n*stride,len(block)):
                chunk = block[:n*stride-pos]
                write_at(fd,chunk,pos)
                setup_bytes += len(chunk)
        os.fdatasync(fd)
        setup_ns, setup_cpu = elapsed(start)
        lat=[]
        start=clock()
        for payload,off in zip(payloads,offsets):
            t=time.perf_counter_ns()
            write_at(fd,payload,off)
            os.fdatasync(fd)
            lat.append(time.perf_counter_ns()-t)
        loop_ns,loop_cpu=elapsed(start)
        logical,allocated=space(fd)
        os.close(fd)
        fd=os.open(Path(d)/"data",os.O_RDONLY)
        expected=dict(zip(offsets,payloads))
        assert all(pread_at(fd,width,p)==b for p,b in expected.items())
        os.close(fd)
    return dict(mode=mode,seed=seed,ops=n,setup_bytes=setup_bytes,setup_ns=setup_ns,
                setup_cpu_ns=setup_cpu,loop_ns=loop_ns,loop_cpu_ns=loop_cpu,
                p95_ns=q(lat,.95),p99_ns=q(lat,.99),p999_ns=q(lat,.999),
                logical_bytes=logical,allocated_bytes=allocated,live_offsets=len(expected))

if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("--workdir",required=True,type=Path)
    p.add_argument("--output",required=True,type=Path)
    p.add_argument("--cpu",type=int,default=3)
    a=p.parse_args()
    os.sched_setaffinity(0,{a.cpu})
    modes=["grow","reserve","initialized","hot"]
    with a.output.open("x",buffering=1) as out, open("/tmp/nazo-state-round5-timing.lock","a") as lock:
        for i in range(8):
            cycle=modes[i%4:]+modes[:i%4]
            if i>=4:
                cycle.reverse()
            fcntl.flock(lock,fcntl.LOCK_EX)
            try:
                for position,mode in enumerate(cycle):
                    row=trial(a.workdir,mode,1024,381+i)
                    row["position"]=position
                    print(json.dumps(row,separators=(",",":")),file=out)
            finally:
                fcntl.flock(lock,fcntl.LOCK_UN)
