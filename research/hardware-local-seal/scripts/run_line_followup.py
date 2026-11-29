#!/usr/bin/env python3
"""Longer repetition of the frozen line hypothesis; no claim of formal causality."""
import csv
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import time

ROOT=Path(__file__).resolve().parents[1]
REPO=ROOT.parents[1]
binary=ROOT/'prototype/target/release/hardware-local-seal'
output=ROOT/'results'
receipt={'source_commit':subprocess.check_output(['git','rev-parse','HEAD'],cwd=REPO,text=True).strip(),
    'binary_source_commit':'e7817ec3de33b4545d87cc2f4b64adbbe0f83722',
    'binary_sha256':hashlib.sha256(binary.read_bytes()).hexdigest(),
    'hypothesis':'Longer windows check whether early line-support hot-row/tail patterns and achieved rate persist. Same fixed binary, layout, requests, and case order; still exploratory.',
    'repeats':3,'milliseconds_per_case':1000,'timeout_per_process_s':30,'complete':False,'runs':[]}
assert receipt['binary_sha256']=='6963f9695aa5d03c7da4036b7a7e3171cec595227bcf852a8fbca0fb58a3c8d4'
rows=[]
for repeat in range(3):
    t=time.monotonic()
    run=subprocess.run([str(binary),'lines','1000'],cwd=REPO,capture_output=True,text=True,timeout=30)
    receipt['runs'].append({'repeat':repeat,'returncode':run.returncode,'wall_s':time.monotonic()-t,
        'stdout_sha256':hashlib.sha256(run.stdout.encode()).hexdigest(),'stderr':run.stderr})
    if run.returncode:raise RuntimeError(run.stderr)
    rows.extend(dict(repeat=repeat,**json.loads(line)) for line in run.stdout.splitlines())
    with (output/'line-followup-runs.csv').open('w',newline='') as file:
        writer=csv.DictWriter(file,fieldnames=list(rows[0]));writer.writeheader();writer.writerows(rows)
    (output/'line-followup-receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
    print(json.dumps(receipt['runs'][-1]),flush=True)
groups={}
for row in rows:groups.setdefault((row['name'],row['track']),[]).append(row)
summary=[]
for (name,track),data in sorted(groups.items()):
    row={'name':name,'track':track,'repeats':len(data)}
    for metric in ['ops_per_s','retries_per_op','samples','p95_ns','p99_ns','p999_ns']:
        values=[r[metric] for r in data]
        row[metric+'_median']=statistics.median(values)
        row[metric+'_min']=min(values);row[metric+'_max']=max(values)
    summary.append(row)
with (output/'line-followup-summary.csv').open('w',newline='') as file:
    writer=csv.DictWriter(file,fieldnames=list(summary[0]));writer.writeheader();writer.writerows(summary)
receipt.update(complete=True,all_pins_pass=all(r['pin_ok'] for r in rows),
    raw_rows=len(rows),summary_rows=len(summary),
    raw_sha256=hashlib.sha256((output/'line-followup-runs.csv').read_bytes()).hexdigest(),
    summary_sha256=hashlib.sha256((output/'line-followup-summary.csv').read_bytes()).hexdigest())
(output/'line-followup-receipt.json').write_text(json.dumps(receipt,indent=2)+'\n')
