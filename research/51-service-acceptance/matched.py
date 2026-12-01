"""Equal-work CPU and mixed active/idle tests, in counterbalanced order."""
import fcntl
import json
import os
from pathlib import Path
import sys
from types import SimpleNamespace
sys.path.insert(0,str(Path('research/75-service/round77').resolve()))
import study

cpus=sorted(os.sched_getaffinity(0))
assert len(cpus)>=4
binary=Path('bin').resolve()
cfg=SimpleNamespace(server_core=cpus[0],producer=cpus[1],workers=cpus[2:6],load=binary/'load',
                    poller=binary/'study',epoller=binary/'study')
with open('results/matched.jsonl','x') as out, open(study.LOCK,'a') as lock:
    for rep in range(4):
        arms=['poller','epoller'] if rep%2==0 else ['epoller','poller']
        cases=[(4,500,12000,12),(64,384,60000,4)]
        for active,idle,cfg.rate,seconds in (cases if rep%2==0 else cases[::-1]):
            fcntl.flock(lock,fcntl.LOCK_EX)
            try:
                for arm in arms:
                    row=study.scaled(cfg,arm,active,idle,seconds,rep)
                    print(json.dumps(row,separators=(',',':')),file=out,flush=True)
                    print('matched',rep,arm,active,idle,cfg.rate,row['completed'],row['dropped'],flush=True)
            finally:
                fcntl.flock(lock,fcntl.LOCK_UN)
