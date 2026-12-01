#!/usr/bin/env python3
import argparse,fcntl,hashlib,json,os,resource,subprocess,time
from pathlib import Path
p=argparse.ArgumentParser()
p.add_argument('--binary',type=Path,required=True);p.add_argument('--core',type=int,required=True)
p.add_argument('--output',type=Path,required=True);p.add_argument('--rounds',type=int,default=3)
a=p.parse_args();sha=hashlib.sha256(a.binary.read_bytes()).hexdigest()
with open('/tmp/nazo-state-round5-timing.lock','a') as lock,a.output.open('x') as out:
 fcntl.flock(lock,fcntl.LOCK_EX)
 combinations=[(mode,payload) for mode in ['move','channel','thread','event'] for payload in ['token','connection']]
 for rep in range(a.rounds):
  for mode,payload in (combinations if rep%2==0 else combinations[::-1]):
   before=resource.getrusage(resource.RUSAGE_CHILDREN);start=time.monotonic_ns()
   result=subprocess.run(['taskset','-c',str(a.core),str(a.binary),'--handoff82',mode,payload,'200000'],check=True,text=True,capture_output=True)
   wall=time.monotonic_ns()-start;after=resource.getrusage(resource.RUSAGE_CHILDREN)
   row=json.loads(result.stdout);row.update(rep=rep,payload=payload,elf_sha256=sha,
    lifecycle_cpu_ns=round((after.ru_utime+after.ru_stime-before.ru_utime-before.ru_stime)*1e9),
    lifecycle_wall_ns=wall,maxrss_kib=after.ru_maxrss)
   print(json.dumps(row),file=out,flush=True)
   print(rep,mode,payload,round(row['cpu_ns']/row['roundtrips']),flush=True)

