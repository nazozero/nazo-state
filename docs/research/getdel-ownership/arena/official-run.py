"""Test arena × engine interaction using the byte-identical #71 interfaces ELF."""
from pathlib import Path
import csv
import fcntl
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

source, output = map(lambda p:Path(p).resolve(),sys.argv[1:3])
here = Path(__file__).resolve().parent
source_id=hashlib.file_digest(source.open("rb"),"sha256").hexdigest()
# Balanced Williams sequences across four complete sets.
conditions = [("nazo","default"),("nazo","one"),("kevy","default"),("kevy","one")]
orders = [(0,1,3,2),(1,2,0,3),(2,3,1,0),(3,0,2,1)]
with tempfile.TemporaryDirectory() as scratch, output.open("x") as f, open("/tmp/nazo-state-round5-timing.lock","a") as lock:
    folder=Path(scratch)
    so,xml=folder/"count.so",folder/"malloc-info.xml"
    subprocess.run(["cc","-O2","-shared","-fPIC","-Wall","-Wextra","-Werror","-o",str(so),str(here/"count.c")],check=True)
    common=dict(os.environ,LD_PRELOAD=str(so),GETDEL_MALLOC_INFO_PATH=str(xml))
    for n in ("GLIBC_TUNABLES", "MALLOC_ARENA_MAX", "MALLOC_ARENA_TEST", "LD_PRELOAD"):
        if os.getenv(n): raise ValueError("run in a clean glibc environment: "+n)
    writer=None
    for rep,order in enumerate(orders):
        for stride in [(0,4),(4,0)][rep%2]:
            fcntl.flock(lock,fcntl.LOCK_EX)
            try:
                for pos,idx in enumerate(order):
                    engine,policy=conditions[idx]
                    env=common.copy()
                    if policy=="one": env["GLIBC_TUNABLES"]="glibc.malloc.arena_max=1"
                    cmd=["taskset","-c","0",source,engine,"getdel","4","524288","64","131072",
                         str(stride),"uniform",str(0x66f000+rep),"1,2,3,4","256","-","0"]
                    xml.unlink(missing_ok=True)
                    data=json.loads(subprocess.check_output(cmd,env=env,timeout=60))
                    heaps=len(ET.parse(xml).getroot().findall("heap"))
                    assert heaps>=1 and (policy=="default" or heaps==1)
                    assert data["oracle_passed"] and data["errors"]==0
                    assert data["checked_calls"]==data["operations"]==524288
                    api=data["api"]
                    assert api["samples"]==(131072 if stride else 0)
                    row = dict(rep=rep,pos=pos,engine=engine,policy=policy,heaps=heaps,stride=stride,
                               n=data["operations"],wall_ns=data["wall_ns"],cpu_ns=data["cpu_ns"],
                               worker_ns=data["worker_cpu_ns"],rss_kib=data["peak"]["rss_kib"],pss_kib=data["peak"]["pss_kib"],
                               samples=api["samples"],p95=api["p95"],p99=api["p99"],p999=api["p999"],elf=source_id)
                    if writer is None: writer=csv.DictWriter(f,list(row)); writer.writeheader()
                    writer.writerow(row); f.flush()
            finally:
                fcntl.flock(lock,fcntl.LOCK_UN)
