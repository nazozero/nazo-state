"""Run rejection, success and no-op controls on a filesystem chosen by the caller."""
import argparse
import csv
import os
from pathlib import Path
import subprocess
import sys
import tempfile

p = argparse.ArgumentParser()
p.add_argument("binary",type=Path)
p.add_argument("--storage",type=Path,default=Path(tempfile.gettempdir()))
p.add_argument("--lock",type=Path,help="optional shared POSIX microbenchmark lock")
p.add_argument("--rounds",type=int,default=6)
p.add_argument("--ops",type=int,default=12000)
p.add_argument("--workers",type=int,default=6)
p.add_argument("--cases",default="75-replay,success,all-replay,75-occupied,hot-75,single-75,single-success,read,mix-read")
p.add_argument("--check-only",action="store_true")
a=p.parse_args()
exe=str(a.binary.resolve())
if a.check_only:
    for durability in ["write","sync"]:
        for mode in ["direct","probe"]:
            with tempfile.TemporaryDirectory(dir=a.storage) as tmp:
                subprocess.run([exe,tmp,"check",mode,durability],check=True)
    print("duplicate/TTL/occupied/concurrent single-consume/atomic read/reopen passed in Write and Sync")
    sys.exit()
print("round,case,workers,mode,requests,samples,wall_ns,cpu_ns,p99_ns,success,callbacks,wal_bytes",flush=True)
cases=a.cases.split(",")
for r in range(a.rounds):
    for case in cases[r%len(cases):]+cases[:r%len(cases)]:
        workers=1 if case.startswith("single-") else a.workers
        with tempfile.TemporaryDirectory(dir=a.storage) as tmp:
            cmd=[exe,tmp,case,str(workers),str(a.ops),str(r)]
            if a.lock:
                import fcntl
                with a.lock.open("a") as lock:
                    fcntl.flock(lock,fcntl.LOCK_EX)
                    res=subprocess.run(cmd,text=True,capture_output=True)
            else:
                res=subprocess.run(cmd,text=True,capture_output=True)
            if res.returncode: raise RuntimeError(res.stderr)
            rows=list(csv.reader(res.stdout.splitlines()))
            assert len(rows)==2 and rows[0][9:]==rows[1][9:], (case,rows)
            sys.stdout.write(res.stdout);sys.stdout.flush()
