#!/usr/bin/env python3
"""Exact retained-support/RSS/PSS evidence, separate from timing instrumentation."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import time

ROOT=Path(__file__).resolve().parents[1]
REPO=ROOT.parents[1]
parser=argparse.ArgumentParser()
parser.add_argument('--binary',type=Path,default=ROOT/'prototype/target/release/lifecycle')
parser.add_argument('--feature',default='release-narrowing')
args=parser.parse_args()
binary=args.binary.resolve()
sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
receipt={'source_commit':subprocess.check_output(['git','rev-parse','HEAD'],cwd=REPO).decode().strip(),
         'binary_sha256':sha(binary),'feature':args.feature,
         'scope':'real touched memory and exact native drops; allocator RSS is distinct from live objects; no throughput claim',
         'source_sha256':{str(p.relative_to(REPO)):sha(p) for p in [ROOT/'prototype/src/lib.rs',ROOT/'prototype/src/bin/lifecycle.rs']},
         'runs':[],'complete':False}
for backend in ('cut','arc_swap'):
    for mode in ('point','root'):
        command=[str(binary),backend,mode]
        start=time.monotonic()
        run=subprocess.run(command,cwd=REPO,text=True,capture_output=True,timeout=30)
        record={'command':command,'status':run.returncode,'wall_s':time.monotonic()-start,'stderr':run.stderr,
                'rows':[json.loads(line) for line in run.stdout.splitlines() if line]}
        receipt['runs'].append(record)
        assert run.returncode==0,record
        assert len(record['rows'])==6
        assert record['rows'][-1]['created']==record['rows'][-1]['dropped']==2112
receipt['complete']=True
(ROOT/'results/lifecycle.json').write_text(json.dumps(receipt,indent=2)+'\n')
print(json.dumps({'complete':True,'processes':4,'phase_rows':24}))
