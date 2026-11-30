#!/usr/bin/env python3
"""Finite stable-identity lifecycle panel, kept separate from default-read ranking."""
import argparse
import datetime
import fcntl
import hashlib
import json
import math
from pathlib import Path
import random
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]

def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary',required=True)
    parser.add_argument('--output',default=str(HERE/'evidence/local-prepared'))
    args = parser.parse_args()
    binary = Path(args.binary).resolve()
    out = Path(args.output).resolve()
    out.mkdir(parents=True,exist_ok=True)
    assert not (out/'plan.json').exists(), 'Choose a fresh output directory.'
    # No Cartesian-product expansion: baseline amortization, footprint, long-key,
    # shard sensitivity and absence controls each address a distinct uncertainty.
    cells = []
    for key_bytes in (16,64):
        for reuse in (1,2,4,8,32):
            cells.append((65536,key_bytes,256,reuse,100))
    for reuse in (1,4,32):
        cells.append((256,16,256,reuse,100))
        cells.append((65536,256,256,reuse,100))
    for shards in (64,1024):
        cells.append((65536,16,shards,8,100))
    for hit_percent in (0,50):
        cells.append((65536,16,256,8,hit_percent))
    assert len(cells)==20 and len(set(cells))==20
    plan = []
    for repeat in range(5):
        order = list(cells)
        random.Random(2026120142+repeat).shuffle(order)
        for keys,key_bytes,shards,reuse,hits in order:
            # Each cycle constructs/drops handles again; this only lengthens
            # the timed block, never increases reuse of any one handle.
            target_ops = 4_194_304 if hits==0 else 2_097_152
            cycles = math.ceil(target_ops/(keys*reuse))
            ident = f'r{repeat}-n{keys}-k{key_bytes}-s{shards}-u{reuse}-h{hits}'
            cmd = ['taskset','-c','0',str(binary),'--keys',str(keys),'--key-bytes',str(key_bytes),
                   '--value-bytes','64','--shards',str(shards),'--reuse',str(reuse),
                   '--cycles',str(cycles),'--blocks','2','--hit-percent',str(hits),
                   '--seed',str(20261201+repeat),'--components','1']
            plan.append({'id':ident,'repeat':repeat,'keys':keys,'key_bytes':key_bytes,
                         'shards':shards,'reuse':reuse,'hit_percent':hits,'cycles':cycles,'argv':cmd})
    (out/'plan.json').write_text(json.dumps({'candidate':'af3f425c13d345e168eddb91dec60ee53baee237',
        'model':'synthetic stable identity; one fixed shuffled permutation; complete allocation/build/read/drop',
        'binary_sha256':sha(binary),'runner_sha256':sha(__file__),'source_sha256':sha(HERE/'prepared/src/main.rs'),
        'independent_repetitions':5,'phases_within_pid_are_not_independent':True,'plan':plan},indent=2)+'\n')
    for i,row in enumerate(plan):
        with open('/tmp/nazo-state-round5-timing.lock','a+') as lock:
            fcntl.flock(lock,fcntl.LOCK_EX)
            start = datetime.datetime.now(datetime.timezone.utc).isoformat()
            begin = time.monotonic_ns()
            result = subprocess.run(row['argv'],cwd=ROOT,capture_output=True,text=True,timeout=180)
            elapsed = time.monotonic_ns()-begin
            (out/(row['id']+'.stdout.json')).write_text(result.stdout)
            (out/(row['id']+'.stderr.txt')).write_text(result.stderr)
            receipt=dict(row,start_utc=start,end_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                         outer_wall_ns=elapsed,returncode=result.returncode,
                         stdout_sha256=hashlib.sha256(result.stdout.encode()).hexdigest())
            (out/(row['id']+'.receipt.json')).write_text(json.dumps(receipt,indent=2)+'\n')
            if result.returncode:
                raise RuntimeError(f"Retained failed run {row['id']}: {result.stderr[-1000:]}")
            obj=json.loads(result.stdout)
            assert obj['reuse']==row['reuse'] and obj['cycles']==row['cycles']
            # Short rows are preserved and explicitly qualified during analysis.
        print(json.dumps({'completed':i+1,'planned':len(plan),'id':row['id']}),flush=True)

if __name__=='__main__':
    main()
