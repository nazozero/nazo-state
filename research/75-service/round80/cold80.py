#!/usr/bin/env python3
import argparse,fcntl,importlib.util,json,os,sys
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent.parent/'round78'))
import check as old
p=argparse.ArgumentParser()
p.add_argument('--candidate',type=Path,required=True);p.add_argument('--preload',type=Path,required=True)
p.add_argument('--core',type=int,required=True);p.add_argument('--client',type=int,required=True);p.add_argument('--output',type=Path,required=True)
a=p.parse_args();a.saturate=True;os.sched_setaffinity(0,{a.client})
with open(old.r.LOCK,'a') as lock,a.output.open('x') as f:
 fcntl.flock(lock,fcntl.LOCK_EX)
 for rep in range(3):
  result=old.controlled(a,'inline',rep,0)
  assert result['independent_reads_before_release']==0
  print(json.dumps(result|dict(scope='corrected single-executor baseline; actual held sync; no pool')),file=f,flush=True)
print('cold-read boundary complete')

