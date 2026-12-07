"""Repeat production consumer and reply-checked TCP workloads across A, A-repeat, B and peers."""
import argparse
import csv
import hashlib
import importlib.util
import itertools
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile

p=argparse.ArgumentParser(description=__doc__)
p.add_argument('panel',choices=('tcp','embed'))
p.add_argument('repo',type=Path)
p.add_argument('build',type=Path)
p.add_argument('out',type=Path)
p.add_argument('device',type=Path)
args=p.parse_args()
args.out.mkdir(parents=True,exist_ok=True)
args.device.mkdir(parents=True,exist_ok=True)
def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()
def record(file,row):
    print(json.dumps(row,sort_keys=True),file=file,flush=True)
def order(r,ix):
    return list(itertools.permutations(('A','AA','B')))[(r+ix)%6]
def rotation(items,offset):
    i=offset%len(items)
    return items[i:]+items[:i]
def tcp(out,tmp):
    base=args.repo/'research/encoded-engine/continuation/evidence/adoption/tcp-memory'
    spec=importlib.util.spec_from_file_location('peer_tcp',base/'run.py')
    driver=importlib.util.module_from_spec(spec)
    spec.loader.exec_module(driver)
    driver.path=args.out
    servers={}
    for arm in ('A','AA','B'):
        servers[arm]=shutil.copy2(args.build/'bin'/('A.server' if arm=='AA' else f'{arm}.server'),tmp/arm)
    peer_names=['kevy','kivi','redis','valkey']
    hashed={k:digest(v) for k,v in servers.items()}
    hashed.update({k:digest(driver.bins[k]) for k in peer_names})
    meta={'sha256':hashed,'client_sha256':digest(driver.client),'driver_sha256':digest(base/'run.py'),
          'server_cpus':driver.server_cpus,'client_cpus':driver.client_cpus,'threads_option':driver.threads,
          'connections':driver.conns,'ticks_per_second':os.sysconf('SC_CLK_TCK'),'uname':list(platform.uname())}
    (args.out/'tcp-identity.json').write_text(json.dumps(meta,indent=2)+'\n')
    profiles=[profile for profile in driver.profiles if profile[0] in {'get32','set32','mix32-p16','hot-incr','get65536'}]
    for r in range(6):
        for ix,hold in enumerate(profiles):
            label,op,depth,width,count=hold
            profile=(label,op,depth,width,count*(2 if label=='get65536' else 1))
            groups=rotation(['nazo',*peer_names],r+ix)
            for group in groups:
                arms=order(r,ix) if group=='nazo' else (group,)
                for arm in arms:
                    if group=='nazo':
                        driver.bins['nazo']=servers[arm]
                    row=driver.run(group,profile,r+1)
                    assert row['validated'] and row['ops']==driver.conns*profile[-1]
                    row.update(arm=arm,sha256=hashed[arm],order=groups.index(group),within_order=arms.index(arm))
                    record(out,row)
def embed(out,tmp):
    hashed={}
    for arm in ('A','AA','B','kevy'):
        src='B.embedded' if arm=='B' else 'A.embedded'
        shutil.copy2(args.build/'bin'/src,tmp/arm)
        hashed[arm]=digest(tmp/arm)
    meta={'sha256':hashed,'single_cpu':'2','two_cpus':'2,3','uname':list(platform.uname()),
          'device':subprocess.check_output(['df','-PT',str(args.device)],text=True).strip().splitlines()[-1]}
    (args.out/'embed-identity.json').write_text(json.dumps(meta,indent=2)+'\n')
    cases=[]
    for workers in (1,2):
        for workload in ('borrow','owned','set','mix80','take-put','atomic-incr'):
            cases.append(('memory',workload,64,workers,524288,32 if workload=='atomic-incr' else 32768))
    cases+=[('memory','owned',4096,1,262144,4096),('memory','mix80',4096,2,262144,4096)]
    for workers in (1,2):
        cases+=[('write','set',64,workers,16384,1024),('sync','set',64,workers,1024,128)]
    for r in range(6):
        for ix,(mode,op,width,workers,n,keys) in enumerate(cases):
            seed=0x33c0ffee+r*313
            arms=list(order(r,ix))
            arms.insert((r+ix)%4,'kevy')
            for pos,arm in enumerate(arms):
                with tempfile.TemporaryDirectory(dir=args.device) as store:
                    affinity='2' if workers==1 else '2,3'
                    cli=['taskset','-c',affinity,str(tmp/arm),'kevy' if arm=='kevy' else 'nazo',mode,op,
                         *map(str,(width,workers,n,keys,seed)),store]
                    proc=subprocess.run(cli,capture_output=True,text=True,timeout=150,check=True)
                    row=json.loads(proc.stdout)
                    assert row['ops']==n and row['verified_rows']==keys
                    row.update(round=r+1,arm=arm,sha256=hashed[arm],position=pos,affinity=affinity)
                    record(out,row)
with tempfile.TemporaryDirectory(prefix='peer-panel-') as separated, (args.out/f'{args.panel}.jsonl').open('x') as output:
    (tcp if args.panel=='tcp' else embed)(output,Path(separated))
