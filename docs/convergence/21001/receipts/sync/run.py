"""Six fixed-work, same-ELF static/dynamic comparisons on ext4. Use with sync_cost.rs."""
import argparse
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import shutil
import statistics
import struct
import subprocess
import tempfile
import time
import zlib

def digest(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

def wal(path):
    data=path.read_bytes()
    assert data[:8]==b'NZSTATE1'
    i=8; frames=0
    while i<len(data):
        size, inverse, crc=struct.unpack_from('<QQI',data,i)
        payload=data[i+20:i+20+size]
        assert inverse==size^0xffffffffffffffff and len(payload)==size and zlib.crc32(payload)==crc
        i+=20+size;frames+=1
    assert i==len(data)
    return frames,digest(path)

def run(a):
    a.out.mkdir()
    assert a.cpu in os.sched_getaffinity(0)
    fs=subprocess.check_output(['findmnt','-no','SOURCE,FSTYPE,OPTIONS','-T',a.data_root],text=True).strip()
    assert fs.split()[1]=='ext4'
    order={str(i):(['static','dynamic'] if i%2 else ['dynamic','static']) for i in range(1,7)}
    p=dict(source=a.source,elf_sha256=digest(a.binary),driver=digest(Path(__file__)),
           driver_rs=digest(Path(__file__).with_name('sync_cost.rs')),filesystem=fs,order=order,per_arm=2048,cpu=a.cpu,guest_exclusive=None)
    (a.out/'plan.json').write_text(json.dumps(p,indent=2)+'\n')
    n=p['per_arm']; allrows=[]
    with tempfile.TemporaryDirectory(dir=a.data_root) as temp,open('/tmp/nazo-state-round5-timing.lock','a') as lock:
        root=Path(temp); seed=root/'seed';seed.mkdir()
        def cmd(d,w,m):
            return ['taskset','-c',str(a.cpu),str(a.binary),str(d),str(n),w,m]
        subprocess.run(cmd(seed,'seed','static'),check=True)
        assert wal(seed/'state.wal')[0]==1
        for w in ['replace','remove']:
            for rep in range(1,7):
                fcntl.flock(lock,fcntl.LOCK_EX)
                try:
                    for mode in order[str(rep)]:
                        d=root/'run';shutil.copytree(seed,d)
                        proc=subprocess.run(cmd(d,w,mode),capture_output=True,check=True,text=True,timeout=120)
                        lines=proc.stdout.splitlines()
                        times=list(map(int,lines[:-1]))
                        assert not proc.stderr and len(times)==n and lines[-1].split()[0]=='RESULT'
                        wall,cpu,alloc,realloc,rss,pss=map(int,lines[-1].split()[1:])
                        frames,sha=wal(d/'state.wal')
                        assert frames==n+1
                        sample=a.out/f'{w}-{rep}-{mode}.txt'
                        sample.write_text(proc.stdout)
                        times.sort()
                        row=dict(cell=w,round=rep,arm=mode,n=n,wall=wall,cpu=cpu,alloc=alloc,realloc=realloc,
                                 rss_kib=rss,pss_kib=pss,p95=times[math.ceil(.95*n)-1],p99=times[math.ceil(.99*n)-1],
                                 p999=None,wal_frames=frames,wal_sha256=sha,stdout_sha256=digest(sample),live_and_reopen_keys=2*n)
                        allrows.append(row)
                        with (a.out/'rows.jsonl').open('a') as f:print(json.dumps(row),file=f)
                        shutil.rmtree(d)
                finally:fcntl.flock(lock,fcntl.LOCK_UN)
            assert len({r['wal_sha256'] for r in allrows if r['cell']==w})==1
    summary={}
    for w in ['replace','remove']:
        pairs=[{r['arm']:r for r in allrows if (r['cell'],r['round'])==(w,i)} for i in range(1,7)]
        for k in ['wall','cpu','alloc','realloc','rss_kib','pss_kib','p95','p99']:
            b=[p['static'][k] for p in pairs]; c=[p['dynamic'][k] for p in pairs]
            v=[(x/y if k=='wall' else y/x) if x and y else None for x,y in zip(b,c)]
            name='ops_per_sec' if k=='wall' else k
            absolute=lambda l: [(n*1e9/x if k=='wall' else x/n if k in ['cpu','alloc','realloc'] else x) for x in l]
            summary[w+'/'+name]=dict(pairs=v,median=statistics.median(v) if None not in v else None,
                                     static_median=statistics.median(absolute(b)),dynamic_median=statistics.median(absolute(c)))
    (a.out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n')
    print(f'Verified 24 fresh measured processes, {24*n:,} operations')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('binary',type=Path);p.add_argument('source');p.add_argument('out',type=Path)
    p.add_argument('data_root',type=Path);p.add_argument('--cpu',type=int,default=6)
    run(p.parse_args())
