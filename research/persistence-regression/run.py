#!/usr/bin/env python3
"""Frozen complete-path runs. No retry or slow-observation exclusion."""
import argparse
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def command(*argv):
    p = subprocess.run(argv, text=True, capture_output=True)
    return dict(argv=argv, status=p.returncode, stdout=p.stdout, stderr=p.stderr)


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--binary', type=Path, required=True)
    p.add_argument('--output', type=Path, required=True)
    p.add_argument('--data', type=Path, required=True)
    p.add_argument('--plan', choices=['ablation', 'main', 'lifecycle', 'diagnostic', 'smoke'], required=True)
    p.add_argument('--redis', type=Path)
    p.add_argument('--valkey', type=Path)
    p.add_argument('--ops', type=int)
    p.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    a = p.parse_args()
    binary = a.binary.resolve()
    a.output.mkdir(parents=True, exist_ok=False)
    a.data.mkdir(parents=True, exist_ok=True)
    scenarios = [('write',1,64),('write',4,64),('write',4,4096),('tx2',4,64),('mixed50',4,64)]
    engines = ['baseline','prior','candidate','kevy','redis','valkey']
    repeats, ops, keys = 3, 100000, 256
    if a.plan == 'ablation':
        engines = ['baseline','lazy','writev','prior','candidate']
        scenarios, repeats = [('write',1,64),('write',4,4096)], 4
    elif a.plan == 'lifecycle':
        engines, scenarios, repeats, ops, keys = ['baseline','prior','candidate'], [('write',4,64),('write',4,4096)], 2, 16384, 8192
    elif a.plan == 'diagnostic':
        engines, scenarios, repeats, ops = ['baseline','lazy','writev','prior','candidate'], [('write',1,64),('write',4,4096)], 1, 12000
    elif a.plan == 'smoke':
        engines, repeats, ops = ['baseline','lazy','writev','prior','candidate','kevy'], 1, 128
    if a.ops:
        ops = a.ops
    if a.plan == 'main':
        assert a.redis and a.valkey
    runs = []
    for rep in range(repeats):
        block = scenarios.copy()
        random.Random(492026 + rep).shuffle(block)
        for workload, workers, payload in block:
            # Rotated/reversed order is declared before any observations.
            order = engines[rep % len(engines):] + engines[:rep % len(engines)]
            if rep % 2:
                order.reverse()
            for engine in order:
                runs.append(dict(rep=rep,engine=engine,workload=workload,workers=workers,payload=payload,
                                 ops=ops,keys=keys,shards=1 if engine=='kevy' and workload=='tx2' else 256,
                                 checkpoint=a.plan=='lifecycle'))
    inputs = {str(x.relative_to(ROOT)):digest(x) for x in sorted((HERE/'bench'/'generated').rglob('*.rs'))}
    inputs.update({str(x.relative_to(ROOT)):digest(x) for x in [HERE/'bench'/'Cargo.toml', HERE/'bench'/'Cargo.lock', HERE/'bench'/'src'/'main.rs']})
    affinity = sorted(os.sched_getaffinity(0))[:8]
    metadata = dict(schema=1,plan=a.plan,runs=runs,source_revision=command('git','rev-parse','HEAD'),
                    source_status=command('git','status','--porcelain'),inputs_sha256=inputs,
                    variants=json.loads((HERE/'bench'/'generated'/'sources.json').read_text()),
                    binary=str(binary),elf_sha256=digest(binary),affinity=affinity,
                    environment={'uname':command('uname','-a'),'cpu':command('lscpu'),
                                 'filesystem':command('findmnt','-T',str(a.data.resolve())),
                                 'rustc':command('rustc','--version','--verbose')},
                    started_unix=time.time(),lock=str(a.lock),
                    scope='Ext4 guest / synchronous acknowledged operations; no physical power-loss proof; no retries.')
    (a.output/'manifest.json').write_text(json.dumps(metadata,indent=2)+'\n')
    with (a.output/'index.jsonl').open('w') as log:
        for i,item in enumerate(runs,1):
            print(json.dumps({'waiting':i,'total':len(runs),'case':item}),flush=True)
            with a.lock.open('a') as lock:
                fcntl.flock(lock,fcntl.LOCK_EX)
                assert digest(binary)==metadata['elf_sha256'], 'binary changed'
                assert all(digest(ROOT/k)==v for k,v in inputs.items()), 'measured sources changed'
                need=(item['ops']+keys+1000)*(item['payload']+256)*(2 if item['workload']=='tx2' else 1)
                assert shutil.disk_usage(a.data).free>need+128*1024**2
                argv=[str(binary),'--engine',item['engine'],'--workload',item['workload'],
                      '--workers',str(item['workers']),'--keys',str(keys),'--payload',str(item['payload']),
                      '--ops',str(item['ops']),'--warmup-ops','128' if a.plan=='smoke' else '1000',
                      '--shards',str(item['shards']),'--directory',str(a.data.resolve())]
                if item['checkpoint']:
                    argv+=['--checkpoint']
                if item['engine'] in ['redis','valkey']:
                    argv+=['--server',str(getattr(a,item['engine']).resolve())]
                started=time.time()
                result=subprocess.run(argv,cwd=ROOT,text=True,capture_output=True,timeout=900,
                                      preexec_fn=lambda:os.sched_setaffinity(0,set(affinity)))
                row=dict(index=i,case=item,argv=argv,started_unix=started,finished_unix=time.time(),
                         exit_code=result.returncode,stderr=result.stderr)
                if result.returncode==0:
                    row['result']=json.loads(result.stdout)
                    assert row['result']['measurement']['completed']==item['ops']
                    assert row['result']['verification']['all_payload_bytes']
                    assert row['result']['recovery']['all_payload_bytes']
                else:
                    row['stdout']=result.stdout
                name=f'run-{i:03}.json.gz'
                with gzip.GzipFile(filename=str(a.output/name),mode='wb',mtime=0) as f:
                    f.write(json.dumps(row,separators=(',',':')).encode())
                log.write(json.dumps(dict(index=i,case=item,file=name,sha256=digest(a.output/name),exit_code=result.returncode))+'\n')
                log.flush()
            if result.returncode:
                raise RuntimeError(f'failed run {i}; retained without retry: {result.stderr}')
            m=row['result']['measurement']
            print(json.dumps({'completed':i,'total':len(runs),'case':item,'rate':m['operations_per_second'],
                              'cpu_ns':m['cpu_ns_per_operation'],'p99_ns':m['latency_ns']['p99']}),flush=True)
    (a.output/'COMPLETE.json').write_text(json.dumps(dict(runs=len(runs),elf_sha256=metadata['elf_sha256'],finished_unix=time.time()))+'\n')


if __name__=='__main__':
    main()
