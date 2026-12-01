#!/usr/bin/env python3
"""Compare two eager recovery traversals over the same two-slot file."""
import argparse
import errno
import fcntl
import json
import os
import random
import tempfile
from pathlib import Path
from record_control import Store, clock, elapsed, space

def extent_recover(store):
    size=space(store.fd)[0]
    group_bytes=2*store.stride
    values=[(None,None)] * store.groups
    end=0
    last=-1
    count=0
    while end<size:
        try:
            start=os.lseek(store.fd,end,os.SEEK_DATA)
        except OSError as e:
            if e.errno==errno.ENXIO:
                break
            raise
        end=os.lseek(store.fd,start,os.SEEK_HOLE)
        if end<=start:
            raise RuntimeError("nonadvancing filesystem extent report")
        count+=1
        for g in range(max(last+1,start//group_bytes),(end-1)//group_bytes+1):
            values[g]=store.recover_group(g)
            last=g
    return values,count

if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("--workdir",required=True,type=Path)
    p.add_argument("--output",required=True,type=Path)
    p.add_argument("--cpu",type=int,default=3)
    a=p.parse_args()
    os.sched_setaffinity(0,{a.cpu})
    with a.output.open("x",buffering=1) as out, open("/tmp/nazo-state-round5-timing.lock","a") as lock:
        for groups,active in [(8192,16),(128,128)]:
            for i in range(6):
                with tempfile.TemporaryDirectory(dir=a.workdir) as path:
                    d=Path(path)
                    ids=random.Random(701+i).sample(range(groups),active)
                    value=b"v"*64
                    st=Store("direct",d,64,groups,True)
                    expect=[(None,None)]*groups
                    for group in ids:
                        st.apply(group,"setboth",(value,value))
                        expect[group]=(None,None) if group % 5 == 0 else (value,None)
                        st.apply(group,"setboth",expect[group])
                    os.close(st.fd)
                    fcntl.flock(lock,fcntl.LOCK_EX)
                    try:
                        order=("dense","extent") if i%2==0 else ("extent","dense")
                        for mode in order:
                            t=clock()
                            st=Store("direct",d,64,groups,False)
                            values,n=(st.recover(),0) if mode=="dense" else extent_recover(st)
                            wall,cpu=elapsed(t)
                            assert values==expect
                            os.close(st.fd)
                            print(json.dumps(dict(groups=groups,active=active,seed=701+i,
                                mode=mode,wall_ns=wall,cpu_ns=cpu,read_bytes=st.stats["read_bytes"],
                                read_calls=st.stats["read_calls"],reported_extents=n)),file=out)
                    finally:
                        fcntl.flock(lock,fcntl.LOCK_UN)
