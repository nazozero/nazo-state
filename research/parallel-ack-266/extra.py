import os, sys, subprocess as sp, tempfile, json
from pathlib import Path
p=Path.cwd()
def run(args,**env):
 return sp.run(list(map(str,args)),capture_output=True,text=True,timeout=40,env=dict(os.environ,**env))
def check(name):
 with tempfile.TemporaryDirectory(dir=p) as td:
  t=Path(td); db=t/'db'; cli=p/'full/txn266'
  if name in ('ok','data-error','proof-error'):
   z=run([p/'full/race266',t],RACE_MODE=name,RACE_DIR=td,LD_PRELOAD=str(p/'full/race.so')); assert z.returncode==0,(z.returncode,z.stderr);return z.stdout.strip()
  if name in ('before','after'):
   assert run([cli,'fill',db]).returncode==0
   z=run([cli,'mutate',db],CKCUT=name,LD_PRELOAD=str(p/'full/ckcut.so')); assert z.returncode=={'before':83,'after':84}[name],(z.returncode,z.stderr)
   q=run([cli,'read',db,48]);assert q.returncode==0 and set(map(int,q.stdout.split()))==set(range(48));return '48 whole transactions'
  z=run([cli,'error',db],SWITCH=str(t/'switch'),CUT=name,LD_PRELOAD=str(p/'full/cut.so'));assert z.returncode==73,(z.returncode,z.stderr)
  q=run([cli,'read',db,3]);s=set(map(int,q.stdout.split()));assert q.returncode==0 and 0 in s and 2 not in s;return sorted(s)
for name in ['ok','data-error','proof-error','payload','header','proof','before','after']:
 try: print(json.dumps(dict(test=name,passed=True,detail=check(name))),flush=True)
 except Exception as e: print(json.dumps(dict(test=name,passed=False,error=repr(e))),flush=True)
for arm in ('base','new','kevy'):
 with tempfile.TemporaryDirectory(dir=p) as td:
  target=Path(td)/'counts';cp=','.join(map(str,sorted(os.sched_getaffinity(0))[:4]))
  z=run(['taskset','-c',cp,p/'arms'/('new' if arm=='kevy' else arm),'kevy' if arm=='kevy' else 'nazo',8,4,16384,'ack','independent','timed',2048,866191,Path(td)/'db'],LD_PRELOAD=str(p/'full/probe.so'),PROBE_FILE=str(target))
  print(json.dumps(dict(probe=arm,rc=z.returncode,counts=target.read_text() if target.exists() else None,result=z.stdout.strip(),stderr=z.stderr[-250:])),flush=True)
