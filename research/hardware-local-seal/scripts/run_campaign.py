#!/usr/bin/env python3
"""Bounded exploratory campaign; minimal numeric evidence, no large traces."""
import argparse
import csv
import hashlib
import json
import math
from pathlib import Path
import random
import resource
import statistics
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]

def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--repeats', type=int, default=3)
    parser.add_argument('--iters', type=int, default=500_000)
    parser.add_argument('--thread-ms', type=int, default=120)
    parser.add_argument('--budget', type=int, default=300)
    args = parser.parse_args()
    binary = ROOT / 'prototype/target/release/hardware-local-seal'
    results = ROOT / 'results'
    results.mkdir(exist_ok=True)
    modes = ['primitives', 'scalar', 'groups', 'native', 'threads', 'lines']
    receipt = {'scope':'exploratory, virtualized host; no PMU evidence',
        'source_commit':subprocess.check_output(['git','rev-parse','HEAD'],cwd=REPO,text=True).strip(),
        'source_status':subprocess.check_output(['git','status','--short'],cwd=REPO,text=True),
        'binary_sha256':digest(binary),'args':vars(args),
        'sources':{str(p.relative_to(REPO)):digest(p) for parent in [ROOT/'prototype', ROOT/'scripts'] for p in sorted(parent.rglob('*'))
                   if p.is_file() and 'target' not in p.parts and '__pycache__' not in p.parts},
        'key_stride':104729,'key_stride_gcd':{str(n):math.gcd(104729,n) for n in [127,4095,65535]},
        'per_process_timeout_s':60,'runs':[],'complete':False,
        'aggregation':'median of per-run values and full min/max; quantiles are medians of separately sampled per-run quantiles, not pooled',
        'timing':'sequential throughput unsampled, latency separate 1/16 pass; concurrent reads sample 1/1024, saturated writers and readers measured over respective barrier-start windows; clock overhead included'}
    rows=[]
    start=time.monotonic()
    for repeat in range(args.repeats):
        random.Random(33+repeat).shuffle(modes)
        for mode in modes:
            if time.monotonic()-start > args.budget:
                raise TimeoutError('campaign budget exhausted; partial receipt preserved')
            amount=args.thread_ms if mode in ('threads','lines') else args.iters
            cmd=[str(binary),mode,str(amount)]
            before=resource.getrusage(resource.RUSAGE_CHILDREN)
            t=time.monotonic()
            run=subprocess.run(cmd,cwd=REPO,capture_output=True,text=True,timeout=60)
            after=resource.getrusage(resource.RUSAGE_CHILDREN)
            entry={'repeat':repeat,'mode':mode,'command':cmd,'status':run.returncode,
                'wall_s':time.monotonic()-t,'child_cpu_s':after.ru_utime+after.ru_stime-before.ru_utime-before.ru_stime,
                'stdout_sha256':hashlib.sha256(run.stdout.encode()).hexdigest(), 'stderr':run.stderr[-3000:]}
            receipt['runs'].append(entry)
            (results/'campaign-receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
            if run.returncode: raise RuntimeError(entry)
            new=[json.loads(line) for line in run.stdout.splitlines()]
            if not all(row['pin_ok'] for row in new): raise RuntimeError('affinity failure')
            rows.extend(dict(repeat=repeat,**row) for row in new)
            with (results/'runs.csv').open('w',newline='') as file:
                writer=csv.DictWriter(file,fieldnames=list(rows[0]))
                writer.writeheader();writer.writerows(rows)
            print(json.dumps({'repeat':repeat,'mode':mode,'rows':len(new),'wall_s':round(entry['wall_s'],3)}),flush=True)
    keys=['name','track','size','readers']
    groups={}
    for row in rows:
        key=tuple(row[k] for k in keys)
        groups.setdefault(key,[]).append(row)
    summary=[]
    for key,group in sorted(groups.items()):
        row=dict(zip(keys,key));row['repeats']=len(group)
        for metric in ['ns_per_op','ops_per_s','retries_per_op','samples','p50_ns','p95_ns','p99_ns','p999_ns']:
            values=[r[metric] for r in group]
            row[metric+'_median']=statistics.median(values)
            if metric in ['ns_per_op','ops_per_s','p99_ns','p999_ns']:
                row[metric+'_min']=min(values);row[metric+'_max']=max(values)
        summary.append(row)
    with (results/'summary.csv').open('w',newline='') as file:
        writer=csv.DictWriter(file,fieldnames=list(summary[0]));writer.writeheader();writer.writerows(summary)
    receipt.update(complete=True,elapsed_s=time.monotonic()-start,raw_rows=len(rows),summary_rows=len(summary),
        runs_sha256=digest(results/'runs.csv'),summary_sha256=digest(results/'summary.csv'))
    (results/'campaign-receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
    print(json.dumps({'complete':True,'rows':len(rows),'summary_rows':len(summary),'seconds':receipt['elapsed_s']}))

if __name__=='__main__':main()
