"""U51 independent, preselected short panels. The service and C's drivers are unmodified."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import subprocess
import sys
import time
from types import SimpleNamespace

parser = argparse.ArgumentParser()
parser.add_argument('suite', choices=['pilot', 'scale', 'sync', 'tail', 'saturation', 'valkey'])
parser.add_argument('--src', type=Path, required=True, help='Pinned research/75-service directory')
parser.add_argument('--bin', type=Path, required=True, help='Directory with final, study, load, sync-probe.so')
parser.add_argument('--out', type=Path, required=True)
parser.add_argument('--valkey', type=Path)
parser.add_argument('--cpus', default='2,3,4,5,6,7')
a = parser.parse_args()
sys.path.insert(0, str(a.src.resolve()/'round77'))
import study
b = a.bin.resolve()
sc, prod, *w = map(int, a.cpus.split(','))
if len(w) < 2:
    raise ValueError('Use separate CPUs for service, producer and two or more workers.')
cfg = SimpleNamespace(candidate=b/'final', poller=b/'study', epoller=b/'study', uncapped=b/'study',
                      sliced=b/'study', load=b/'load', preload=b/'sync-probe.so', valkey=a.valkey,
                      server_core=sc, producer=prod, workers=w, probe=w[0], aggressor=w[1],trace=False)
root = a.out.resolve().parent
root.mkdir(parents=True, exist_ok=True)
def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()
arms = {'scale':['poller','epoller'],'sync':['uncapped','sliced'],
        'valkey':['candidate','valkey']}.get(a.suite,['sliced' if a.suite=='tail' else 'candidate'])
manifest = dict(utc=time.time(), argv=sys.argv, kernel=platform.release(), affinity=sorted(os.sched_getaffinity(0)),
                clock_hz=os.sysconf('SC_CLK_TCK'), cpus=a.cpus, tmpdir=os.getenv('TMPDIR'),
                binaries={str(f):sha(f) for f in {cfg.load,*(getattr(cfg,n) for n in arms),*([cfg.preload] if a.suite=='sync' else [])}})
rows = []
if a.suite in ('pilot','scale','valkey','saturation'):
    cases = {'pilot':[(64,384,40000,3)],'scale':[(4,500,60000,4),(4,0,60000,4)],
             'valkey':[(4,0,60000,4)],'saturation':[(4,0,r,6) for r in (20000,60000,120000,240000)]}[a.suite]
    for rep in range({'pilot':1,'scale':4,'valkey':4,'saturation':2}[a.suite]):
        for n,i,rate,sec in (cases if rep%2==0 else list(reversed(cases))):
            for arm in (arms if rep%2==0 else arms[::-1]):
                rows.append((rep,arm,n,i,rate,sec))
elif a.suite=='sync':
    for rep in range(4):
        for arm in (arms if rep%2==0 else arms[::-1]):
            rows.append((rep,arm,'sync64',0,5))
    for rep in range(2):
        for arm in (arms if rep%2==0 else arms[::-1]):
            rows.append((rep,arm,'sync64',5000,5))
else:
    for rep in range(2):
        for case in (['idle','large','expiry_none','expiry'] if rep==0 else ['expiry','expiry_none','large','idle']):
            rows.append((rep,'sliced',case,0,4))
manifest['runs']=rows
a.out.with_suffix('.manifest.json').write_text(json.dumps(manifest, indent=2)+'\n')
with a.out.open('x') as output, open(study.LOCK,'a') as lock:
    for row in rows:
        fcntl.flock(lock,fcntl.LOCK_EX)
        try:
            if len(row)==6:
                rep,arm,n,i,cfg.rate,cfg.seconds=row
                result=study.scaled(cfg,arm,n,i,cfg.seconds,rep)
            else:
                rep,arm,case,delay,cfg.seconds=row
                cfg.trace=a.suite=='tail'
                result=study.isolated(cfg,arm,case,rep,delay)
        finally:
            fcntl.flock(lock,fcntl.LOCK_UN)
        print(json.dumps(result,separators=(',',':')), file=output,flush=True)
        print(a.suite,row,'completed',result['completed'],'dropped',result['dropped'],flush=True)
