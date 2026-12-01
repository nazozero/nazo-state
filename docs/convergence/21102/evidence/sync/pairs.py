"""Run and independently recalculate the preregistered 21102 sequential Sync pairs."""
import argparse
import fcntl
import hashlib
import itertools
import json
import math
import os
from pathlib import Path
import shutil
import statistics
import struct
import subprocess
import tempfile
import zlib

OLD = 'c0e4b1f21f1eb214c9b0a956e886fdca0f468d61'
N = 2048
ARMS = ('old-dynamic', 'new-dynamic', 'new-static')
PAIRS = [('new-dynamic', 'old-dynamic'), ('new-dynamic', 'new-static')]
LOCK = '/tmp/nazo-state-round5-timing.lock'
def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()
def read(p):
    return json.loads(p.read_bytes())
def save(p, v):
    with p.open('x') as out:
        print(json.dumps(v, indent=2), file=out)
def wal(p):
    data = p.read_bytes()
    assert data[:8] == b'NZSTATE1'
    i, n = 8, 0
    while i < len(data):
        size, inverse, crc = struct.unpack_from('<QQI', data, i)
        payload = data[i+20:i+20+size]
        assert inverse == size ^ 0xffffffffffffffff and len(payload) == size and crc == zlib.crc32(payload)
        i += 20 + size
        n += 1
    assert i == len(data)
    return n, hashlib.sha256(data).hexdigest()
def run(args):
    out = args.out
    out.mkdir()
    fs = subprocess.check_output(['findmnt','-no','SOURCE,FSTYPE,OPTIONS','-T',args.ext4],text=True).strip()
    assert fs.split()[1] == 'ext4' and args.cpu in os.sched_getaffinity(0)
    order = list(itertools.permutations(ARMS))
    binaries = dict(zip(ARMS, [args.old,args.new,args.new]))
    plan = {'n':N,'permutations':order,'workloads':['replace','remove'],'source':[OLD,args.candidate],
            'elf_sha256':{a:sha(p) for a,p in binaries.items()},'cpu':args.cpu,'fs':fs,'lock':LOCK,
            'driver':sha(Path(__file__)),'example':sha(Path(__file__).with_name('sync_cost.rs')),
            'cpu_quota_ancestors':'unknown','physical_exclusivity':'unknown','lock_scope':'complete triple'}
    save(out/'plan.json',plan)
    with open(LOCK,'a') as lock, tempfile.TemporaryDirectory(dir=args.ext4) as temp:
        root=Path(temp)
        seed=root/'seed';seed.mkdir()
        fcntl.flock(lock,fcntl.LOCK_EX)
        subprocess.run(['taskset','-c',str(args.cpu),args.old,seed,str(N),'seed','static'],check=True)
        assert wal(seed/'state.wal')[0]==1
        fcntl.flock(lock,fcntl.LOCK_UN)
        for workload in plan['workloads']:
            for i,arms in enumerate(order,1):
                fcntl.flock(lock,fcntl.LOCK_EX)
                try:
                    for arm in arms:
                        state=root/'state';shutil.copytree(seed,state)
                        mode=arm.split('-')[1]
                        proc=subprocess.run(['taskset','-c',str(args.cpu),binaries[arm],state,str(N),workload,mode],
                                            check=True, timeout=120, capture_output=True)
                        assert not proc.stderr
                        tag=f'{workload}-{i}-{arm}'
                        (out/(tag+'.out')).write_bytes(proc.stdout)
                        frames, digest=wal(state/'state.wal')
                        assert frames==N+1
                        save(out/(tag+'.json'),{'arm':arm,'round':i,'workload':workload,
                             'wal_frames':frames,'wal_sha256':digest,'rows_verified_live_and_reopen':2*N,
                             'elf_sha256':sha(binaries[arm]),'stdout_sha256':sha(out/(tag+'.out'))})
                        shutil.rmtree(state)
                finally:fcntl.flock(lock,fcntl.LOCK_UN)
def calculate(out):
    plan=read(out/'plan.json')
    assert plan['permutations']==[list(o) for o in itertools.permutations(ARMS)] and plan['n']==N
    result=[]
    for work in plan['workloads']:
        observations={}
        hashes=set()
        for i, order in enumerate(plan['permutations'],1):
            for arm in order:
                name=f'{work}-{i}-{arm}'
                r=read(out/(name+'.json'));p=out/(name+'.out');fields=p.read_text().splitlines()
                assert r['elf_sha256']==plan['elf_sha256'][arm] and sha(p)==r['stdout_sha256']
                assert r['wal_frames']==N+1 and r['rows_verified_live_and_reopen']==2*N
                hashes.add(r['wal_sha256'])
                label,*counts=fields.pop().split()
                assert label=='RESULT' and len(fields)==N
                wall,cpu,alloc,realloc,rss,pss=map(int,counts); samples=sorted(map(int,fields))
                observations[i,arm]={'ops_s':N*1e9/wall,'cpu_ns_op':cpu/N,'alloc_op':alloc/N,
                    'realloc_op':realloc/N,'rss_kib':rss,'pss_kib':pss,
                    'p95_ns':samples[math.ceil(.95*N)-1],'p99_ns':samples[math.ceil(.99*N)-1]}
        assert len(hashes)==1
        for top,bottom in PAIRS:
            for metric in observations[1,top]:
                a=[observations[i,top][metric] for i in range(1,7)]
                b=[observations[i,bottom][metric] for i in range(1,7)]
                ratios=[n/d if d else None for n,d in zip(a,b)]
                result.append(dict(work=work,comparison=top+'/'+bottom,metric=metric,
                    numerator_median=statistics.median(a),denominator_median=statistics.median(b),
                    ratios=ratios,median=statistics.median(ratios) if None not in ratios else None))
    return result
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('action',choices=['run','verify'])
    p.add_argument('out',type=Path);p.add_argument('--candidate');p.add_argument('--old',type=Path)
    p.add_argument('--new',type=Path);p.add_argument('--ext4',type=Path);p.add_argument('--cpu',type=int,default=6)
    args=p.parse_args()
    if args.action=='run':
        run(args);save(args.out/'summary.json',calculate(args.out))
    else:
        assert calculate(args.out)==read(args.out/'summary.json')
        print('36 processes, 73,728 two-key commits, complete WAL equality by workload, six triples verified')
