"""Pair the inherited #75 Round82 finite-arrival probe on the two unmodified service ELFs."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import sys
from types import SimpleNamespace

p=argparse.ArgumentParser()
for arg in ('inherited','candidate','baseline','output'):
    p.add_argument('--'+arg,type=Path,required=True)
args=p.parse_args()
sys.path.insert(0,str(args.inherited.resolve()))
from panel82 import run, r
def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

arms={'candidate':args.candidate.resolve(),'fc14d56a':args.baseline.resolve()}
cores=sorted(os.sched_getaffinity(0))
assert cores==[253,254,256,258,260], cores
os.sched_setaffinity(0,{254})
jobs=[(rep,arm) for rep in range(5) for arm in (list(arms) if rep%2==0 else list(reversed(arms)))]
params=dict(core=253,client=254,writer=256,reads=120000,rate=15000,writes=320,preload=None)
out=args.output.resolve()
out.mkdir()
plan=dict(candidate='ce9613752e4dcde5eaca050302e612e53300a7e2',base='fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746',
          inherited='5eed12dba91802e6edf3b2e85395a4883484f672', script=digest(Path(__file__)),
          panel82=digest(args.inherited/'panel82.py'), elf={k:digest(v) for k,v in arms.items()},
          cpus=cores,parameters=params,bursts=[1],jobs=jobs)
(out/'plan.json').write_text(json.dumps(plan,indent=2)+'\n')
plan_sha=digest(out/'plan.json')
with (out/'rows.jsonl').open('x') as dest,open(r.LOCK,'a') as lock:
    for rep,arm in jobs:
        try:
            fcntl.flock(lock,fcntl.LOCK_EX)
            row=run(SimpleNamespace(binary=arms[arm],**params),'inline',1,rep)
        except BaseException as error:
            dest.write(json.dumps(dict(arm=arm,rep=rep,passed=False,error=repr(error),plan_sha256=plan_sha))+'\n')
            dest.flush()
            raise
        finally:
            fcntl.flock(lock,fcntl.LOCK_UN)
        assert row['elf_sha256']==plan['elf'][arm]
        dest.write(json.dumps(dict(row,arm=arm,passed=True,plan_sha256=plan_sha))+'\n')
        dest.flush()
        print(rep,arm,row['reads']['completed'],row['reads']['refused'],flush=True)
