#!/usr/bin/env python3
import argparse,fcntl,importlib.util,json,os,tempfile,time
from pathlib import Path
spec=importlib.util.spec_from_file_location('s78',Path(__file__).with_name('study78.py'))
s=importlib.util.module_from_spec(spec);spec.loader.exec_module(s);r=s.r
spec=importlib.util.spec_from_file_location('c77',Path(__file__).resolve().parent.parent/'round77/check.py')
c=importlib.util.module_from_spec(spec);spec.loader.exec_module(c)
p=argparse.ArgumentParser()
for n in ('candidate','preload','output'):p.add_argument('--'+n,type=Path,required=True)
p.add_argument('--core',type=int,required=True);p.add_argument('--rounds',type=int,default=3)
a=p.parse_args()
with open(r.LOCK,'a') as lock,a.output.open('x') as out:
 fcntl.flock(lock,fcntl.LOCK_EX)
 for rep in range(a.rounds):
  arms=['inline','fresh','reuse'];arms=arms[rep:]+arms[:rep]
  for arm in arms:
   with tempfile.TemporaryDirectory(prefix='nazo78-memory-') as root:
    trim=Path(root)/'trim'
    env=s.env_for('inline' if arm=='inline' else 'pool',a)|{'NAZO78_REUSE':'0' if arm=='fresh' else '1','LD_PRELOAD':str(a.preload),'NAZO78_TRIM':str(trim)}
    with r.server('nazo',a.candidate,a.core,512,sync=True,env=env) as (addr,proc):
     # Fixed warmup changes allocator history equally, then the identical stress.
     churn=c.churn(addr,proc.pid);row=c.boundary(addr,proc.pid)
     trim.touch();t=time.monotonic_ns()
     with r.connection(addr) as ctl:assert r.command(ctl,b'SET',b'trim-diagnostic',b'1')==b'+OK\r\n'
     trim_wall=time.monotonic_ns()-t
     after=r.resources(proc.pid)
     print(json.dumps(dict(rep=rep,arm=arm,churn_final=churn['final_kib'],boundary=row,after_explicit_trim=after,trim_plus_sync_wall_ns=trim_wall,correct=True)),file=out,flush=True)
     print(rep,arm,row['after_close']['Pss'],after['Pss'],flush=True)
