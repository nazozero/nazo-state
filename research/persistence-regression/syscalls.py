#!/usr/bin/env python3
"""Count real WAL submissions between measurement markers, outside timing runs."""
import argparse
from collections import Counter
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


def main():
    p=argparse.ArgumentParser()
    p.add_argument('--binary',type=Path,required=True)
    p.add_argument('--data',type=Path,required=True)
    p.add_argument('--output',type=Path,required=True)
    a=p.parse_args()
    a.output.mkdir(parents=True,exist_ok=False)
    a.data.mkdir(parents=True,exist_ok=True)
    results=[]
    for workers,payload in [(1,64),(4,4096)]:
        for engine in ['baseline','prior','candidate']:
            with open('/tmp/nazo-state-round5-timing.lock','a') as lock:
                fcntl.flock(lock,fcntl.LOCK_EX)
                with tempfile.TemporaryDirectory(prefix='syscall-',dir=a.data) as tmp:
                    trace=Path(tmp)/'trace.txt'
                    command=['strace','-f','-qq','-yy','-s','128','-e','trace=write,writev,fdatasync,fsync',
                             '-o',str(trace),str(a.binary.resolve()),'--engine',engine,'--workload','write',
                             '--workers',str(workers),'--keys','256','--payload',str(payload),'--ops','512',
                             '--warmup-ops','128','--shards','256','--directory',str(a.data.resolve())]
                    r=subprocess.run(command,text=True,capture_output=True,timeout=120,
                                     env=os.environ|{'NAZO_PHASE_MARKERS':'1'})
                    if r.returncode:
                        (a.output/'failure.json').write_text(json.dumps(dict(argv=command,status=r.returncode,stderr=r.stderr)))
                        raise RuntimeError(r.stderr)
                    raw=trace.read_bytes()
                    lines=raw.decode().splitlines()
                    begins=[i for i,line in enumerate(lines) if '"measurement_start"' in line or 'NAZO_PHASE measurement_start' in line]
                    ends=[i for i,line in enumerate(lines) if '"measurement_end"' in line or 'NAZO_PHASE measurement_end' in line]
                    assert len(begins)==len(ends)==1 and begins[0]<ends[0], 'phase markers missing or repeated'
                    phase=lines[begins[0]:ends[0]+1]
                    count=Counter()
                    for line in phase:
                        call=re.search(r'\b(write|writev|fdatasync|fsync)\([^\n]*state\.wal',line)
                        if call:
                            count[call.group(1)]+=1
                    assert count['fdatasync']>0 and count['fsync']==0
                    result=json.loads(r.stdout)
                    assert result['measurement']['completed']==512
                    if workers==1:
                        assert count['fdatasync']==512
                        assert count['write']==(1024 if engine=='baseline' else 512 if engine=='candidate' else 0)
                        assert count['writev']==(512 if engine=='prior' else 0)
                    tag=f'{engine}-{workers}-{payload}'
                    with gzip.GzipFile(filename=str(a.output/(tag+'.phase.txt.gz')),mode='wb',mtime=0) as f:
                        f.write(('\n'.join(phase)+'\n').encode())
                    row=dict(engine=engine,workers=workers,payload=payload,operations=512,
                             wal_syscalls=dict(count),argv=command,
                             elf_sha256=hashlib.sha256(a.binary.read_bytes()).hexdigest(),
                             complete_trace_sha256=hashlib.sha256(raw).hexdigest(),
                             phase_lines=len(phase),verification=result['verification'],recovery=result['recovery'],
                             scope='strace changes scheduling; counts describe only this invocation, not normal timing or physical barriers')
                    results.append(row)
                    print(json.dumps(dict(engine=engine,workers=workers,payload=payload,counts=dict(count))),flush=True)
    (a.output/'summary.json').write_text(json.dumps(results,indent=2)+'\n')


if __name__=='__main__':
    main()
