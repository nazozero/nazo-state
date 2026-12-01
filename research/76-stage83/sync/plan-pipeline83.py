#!/usr/bin/env python3
"""Qualify Pipeline32 batch tails in a separately registered latency pass."""
import json
from pathlib import Path
import sys
from wire83 import MODES, plan_build, sha
if len(sys.argv)!=2:
    raise SystemExit('usage: plan-pipeline83.py NEW_PLAN_JSON')
out=Path(sys.argv[1])
pending=out.with_suffix('.identity-building.json')
MODES['reads']=[
    ('get',1,1,128,32,'latency',3200000),
    ('exists',1,1,128,32,'latency',3200000),
]
plan_build('reads',pending)
plan=json.loads(pending.read_text())
plan['mode']='pipeline-tail'
plan['files'][Path(__file__).name]=sha(Path(__file__))
for row in plan['rows']:
    row['id']=row['id'].replace('reads-','pipe-tail-',1)
with out.open('x') as f:
    json.dump(plan,f,indent=2)
    f.write('\n')
