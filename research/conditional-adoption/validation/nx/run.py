import argparse
import os
import csv
import fcntl
from pathlib import Path
import subprocess
import tempfile
import sys
p=argparse.ArgumentParser()
p.add_argument("binary")
p.add_argument("storage")
p.add_argument("--rounds",type=int,default=6)
p.add_argument("--sync-ops",type=int,default=1200)
p.add_argument("--write-ops",type=int,default=12000)
p.add_argument("--cases",default="hot,spread,mixed,hot-mixed,success,single-success,single-spread")
a=p.parse_args()
w=csv.writer(sys.stdout,lineterminator="\n")
w.writerow("round,case,sync,workers,probe,ops,elapsed_ns,cpu_ns,p99_ns,samples,ok,growth".split(","))
for r in range(a.rounds):
    cases=a.cases.split(",");cases=cases[r%len(cases):]+cases[:r%len(cases)]
    for case in cases:
        for mode in ("write","sync") if r%2==0 else ("sync","write"):
            n=(a.sync_ops if mode=="sync" else a.write_ops) if case in ("mixed","hot-mixed","success","single-success") else max(a.write_ops,40000)
            with tempfile.TemporaryDirectory(dir=a.storage) as t, open("/tmp/nma-bench.lock","a") as lock:
                fcntl.flock(lock,fcntl.LOCK_EX)
                rows=list(csv.reader(subprocess.check_output([a.binary,t,mode,case,str(n),str(2107+r),str(r%2)],text=True).splitlines()))
            assert len(rows)==2 and rows[0][-2]==rows[1][-2],rows
            if mode == "write" or "NX_ORDINARY" in os.environ or rows[0][-2] == "0":
                assert rows[0][-1] == rows[1][-1],rows
            for row in rows:w.writerow([r+1,*row])
            sys.stdout.flush()
