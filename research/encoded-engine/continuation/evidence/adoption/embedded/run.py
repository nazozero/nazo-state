import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

p = argparse.ArgumentParser()
p.add_argument("--binary", type=Path, required=True)
p.add_argument("--root", type=Path, required=True)
p.add_argument("--out", type=Path, required=True)
p.add_argument("--rounds", type=int, default=4)
args = p.parse_args()
args.root.mkdir(exist_ok=True,parents=True)
cases = []
for callers in [1,2]:
    for workload in ["borrow","owned","set","mix80","take-put","atomic-incr"]:
        cases.append(("memory", workload, 64, callers, 524288, 32 if workload=="atomic-incr" else 32768))
cases.extend([("memory","owned",4096,1,262144,4096),("memory","mix80",4096,2,262144,4096)])
for callers in [1,2]:
    cases.append(("write","set",64,callers,16384,1024))
    cases.append(("sync","set",64,callers,1024,128))

for r in range(args.rounds):
    for ix,case in enumerate(cases):
        mode,work,width,threads,count,rows=case
        seed=0x33c0ffee+r*313
        for order,db in enumerate(("nazo","kevy") if (r+ix)%2==0 else ("kevy","nazo")):
            with tempfile.TemporaryDirectory(dir=args.root) as path:
                argv=["taskset","-c", "5" if threads==1 else "5,6",str(args.binary),db,mode,work,*map(str,[width,threads,count,rows,seed]),path]
                out=subprocess.run(argv, capture_output=True,text=True,timeout=150)
                if out.returncode:
                    raise RuntimeError(f"{argv} stdout={out.stdout} stderr={out.stderr}")
                row=json.loads(out.stdout)
                row.update(round=r+1,order=order+1,unix_time=time.time())
                with args.out.open("a") as f:
                    f.write(json.dumps(row,sort_keys=True)+"\n")
