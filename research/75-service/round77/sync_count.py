#!/usr/bin/env python3
"""Count real fdatasync calls for a fixed 1024 acknowledged INCR commands."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import tempfile
import time
from study import LOCK, connection, frame, read, server


def main():
    p=argparse.ArgumentParser()
    for name in ("nazo","redis","valkey","preload","output"):
        p.add_argument("--"+name,type=Path,required=True)
    p.add_argument("--core",type=int,required=True)
    args=p.parse_args()
    with open(LOCK,"a") as lock,args.output.open("x") as out:
        fcntl.flock(lock,fcntl.LOCK_EX)
        for batch in (1,64):
            for arm in ("nazo","redis","valkey"):
                with tempfile.TemporaryDirectory(prefix="nazo77-count-") as root:
                    gate,log=Path(root)/"gate",Path(root)/"sync.csv"
                    env=os.environ|{"LD_PRELOAD":str(args.preload),"NAZO77_SYNC_GATE":str(gate),"NAZO77_SYNC_LOG":str(log),"NAZO77_SYNC_DELAY_US":"0"}
                    binary=getattr(args,arm)
                    with server(arm,binary,args.core,sync=True,env=env) as (addr,proc),connection(addr) as c:
                        gate.touch()
                        start=time.monotonic_ns()
                        for first in range(0,1024,batch):
                            c[0].sendall(frame(b"INCR",b"sync-count")*batch)
                            for i in range(first+1,first+batch+1):assert read(c[1])==i
                        elapsed=time.monotonic_ns()-start
                        gate.unlink()
                    spans=[list(map(int,l.split(","))) for l in log.read_text().splitlines()]
                    assert spans and all(x[-1]==0 for x in spans)
                    print(json.dumps({"arm":arm,"pipeline":batch,"acknowledged_commands":1024,"fdatasync_calls":len(spans),
                        "wall_ns":elapsed,"real_sync_total_ns":sum(x[2]-x[1] for x in spans),
                        "binary_sha256":hashlib.sha256(binary.read_bytes()).hexdigest(),
                        "preload_sha256":hashlib.sha256(args.preload.read_bytes()).hexdigest(),"errors":0}),file=out,flush=True)


if __name__=="__main__":main()
