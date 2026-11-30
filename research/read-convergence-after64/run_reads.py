#!/usr/bin/env python3
"""Frozen default-read cross-host check. Run once; preserve every receipt."""
import argparse
import datetime
import fcntl
import hashlib
import json
import os
import pathlib
import random
import subprocess
import time

ROOT = pathlib.Path(__file__).resolve().parents[2]
HERE = pathlib.Path(__file__).resolve().parent

def sha(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--binary', required=True)
    p.add_argument('--output', default=str(HERE / 'evidence' / 'local-reads'))
    args = p.parse_args()
    binary = pathlib.Path(args.binary).resolve()
    out = pathlib.Path(args.output).resolve()
    out.mkdir(parents=True, exist_ok=True)
    plan_path = out / 'plan.json'
    assert not plan_path.exists(), 'Choose a fresh directory; never overwrite a previous run.'
    plan = []
    for repeat in range(5):
        cells = [(s, t, e) for s in (64,256,1024) for t in (1,4) for e in ('nazo','kevy')]
        random.Random(2026120100 + repeat).shuffle(cells)
        for shard, threads, engine in cells:
            ident = f'r{repeat}-{engine}-s{shard}-t{threads}'
            cpus = '0' if threads == 1 else '0-3'
            cmd = ['taskset','-c',cpus,str(binary),'--engine',engine,'--workload','read',
                   '--mode','memory','--pass','throughput','--threads',str(threads),
                   '--shards',str(shard),'--keys','65536','--payload','64','--seconds','2',
                   '--warmup','0.25','--seed',str(20261201+repeat),
                   '--directory',str(out/'data'/ident)]
            plan.append({'id':ident,'repeat':repeat,'engine':engine,'shards':shard,
                         'threads':threads,'cpus':cpus,'argv':cmd})
    manifest = {'candidate':'af3f425c13d345e168eddb91dec60ee53baee237',
                'binary_sha256':sha(binary),'runner_sha256':sha(__file__),
                'plan':plan,'kind':'cross-host supplemental; not CNB #64',
                'physical_core_qualification':'unknown','pass':'throughput only'}
    plan_path.write_text(json.dumps(manifest,indent=2)+'\n')
    for i, row in enumerate(plan):
        with open('/tmp/nazo-state-round5-timing.lock','a+') as lock:
            fcntl.flock(lock,fcntl.LOCK_EX)
            start = datetime.datetime.now(datetime.timezone.utc).isoformat()
            begin = time.monotonic_ns()
            result = subprocess.run(row['argv'],cwd=ROOT,capture_output=True,text=True,timeout=90)
            elapsed = time.monotonic_ns()-begin
            end = datetime.datetime.now(datetime.timezone.utc).isoformat()
            (out/(row['id']+'.stdout.json')).write_text(result.stdout)
            (out/(row['id']+'.stderr.txt')).write_text(result.stderr)
            receipt = dict(row,start_utc=start,end_utc=end,outer_wall_ns=elapsed,
                           returncode=result.returncode,stdout_sha256=hashlib.sha256(result.stdout.encode()).hexdigest())
            (out/(row['id']+'.receipt.json')).write_text(json.dumps(receipt,indent=2)+'\n')
            if result.returncode:
                raise RuntimeError(f"Retained failed process {row['id']}: {result.stderr[-1000:]}")
            obj = json.loads(result.stdout)
            assert obj['config']['engine'] == row['engine']
        print(json.dumps({'completed':i+1,'planned':len(plan),'id':row['id']}),flush=True)

if __name__ == '__main__':
    main()
