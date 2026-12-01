#!/usr/bin/env python3
"""Run only the frozen new diagnostic set under the project's timing lock."""
import datetime,fcntl,hashlib,json,os,pathlib,subprocess,sys
HERE=pathlib.Path(__file__).resolve().parent
ROOT=HERE.parents[1]
if len(sys.argv)!=2:raise SystemExit('usage: run_controls.py FULL_PATH_BUILD_JSON')
build=pathlib.Path(sys.argv[1]).resolve()
evidence=HERE/'execution';evidence.mkdir(exist_ok=False)
mem=HERE/'memory-control';clock=HERE/'clock-control';full=HERE/'full-path'
commands=[
 {'name':'memory-v2','argv':[sys.executable,str(mem/'run.py'),'--out',str(mem/'results/fixed-v2'),'--threads','1,4','--ops','2097152','--warmup','4096','--rounds','3','--keys','16384','--shards','256','--timeout','600']},
 {'name':'clock64','argv':['taskset','-c','0',str(clock/'target/release/clock-control'),'--ops','3000000','--rounds','3','--bytes','64','--cell','all']},
 {'name':'clock4096','argv':['taskset','-c','0',str(clock/'target/release/clock-control'),'--ops','250000','--rounds','3','--bytes','4096','--cell','put']},
 {'name':'full-path','argv':[sys.executable,str(full/'run.py'),'--build',str(build),'--output',str(full/'results/fixed-001'),'--seconds','2','--rounds','3']},
]
sha=lambda p:hashlib.sha256(pathlib.Path(p).read_bytes()).hexdigest()
plan={'scope':'New controls only; historical matrices not rerun','commands':commands,
 'memory_elf_sha256':sha(mem/'target/release/memory-control'),
 'clock_elf_sha256':sha(clock/'target/release/clock-control'),
 'full_build':json.loads(build.read_text()),'affinity':sorted(os.sched_getaffinity(0)),
 'timing_lock':'/tmp/nazo-state-round5-timing.lock',
 'decision':'Exploratory screen, not adoption. Retain every fixed observation and qualification failure. Never infer ordinary regression from adding unexecuted persistence mechanisms; never infer full-engine improvement from encoding-only results. Any ordinary/write/CPU/tail adverse result remains an open gate; no stronger contract equivalence is imputed.'}
(evidence/'PLAN.json').write_text(json.dumps(plan,indent=2)+'\n')
with open(plan['timing_lock'],'a') as lock:
 fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
 for cmd in commands:
  start=datetime.datetime.now(datetime.timezone.utc).isoformat()
  with (evidence/(cmd['name']+'.stdout')).open('w') as out,(evidence/(cmd['name']+'.stderr')).open('w') as err:
   p=subprocess.run(cmd['argv'],cwd=ROOT,stdout=out,stderr=err,timeout=900)
  row={'name':cmd['name'],'command':cmd['argv'],'started_utc':start,'finished_utc':datetime.datetime.now(datetime.timezone.utc).isoformat(),'returncode':p.returncode}
  (evidence/(cmd['name']+'.receipt.json')).write_text(json.dumps(row,indent=2)+'\n')
  print(json.dumps(row),flush=True)
  if p.returncode:raise SystemExit('stop after failure; partial output retained')
