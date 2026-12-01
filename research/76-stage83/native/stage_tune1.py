#!/usr/bin/env python3
"""Freeze the existing official single-shard tx2 tuning control as a targeted follow-on."""
import argparse
import json
from pathlib import Path
from stage_native import root, active, run, summarize, sha

p=argparse.ArgumentParser()
p.add_argument('action',choices=['freeze','run','summarize'])
p.add_argument('--output',type=Path)
a=p.parse_args()
out=root/'native-tune1'
if a.action=='freeze':
    source=root/'native-stage83/plan.json'
    plan=json.loads(source.read_text())
    old=plan['rows']
    rows=[]
    for x in old:
        if x['work']!='tx2' or x['arm']=='af3f425':continue
        row=dict(x,cell=90 if x['workers']==1 else 91,shards=1)
        row['id']='tune1-'+row['id']
        dest=out/'runs'/row['id']
        row['directory']=str(dest)
        args=x['argv'][:]
        args[args.index('--shards')+1]='1'
        args[args.index('--directory')+1]=str(dest/'data')
        row['argv']=args
        rows.append(row)
    assert len(rows)==40
    plan['rows']=rows
    plan['created_environment']=active.environment()
    plan['policy'].update(lineage=sha(source),scope='official retained single-shard tx2 strong control')
    out.mkdir(exist_ok=False)
    active.save(out/'plan.json',plan)
    print(sha(out/'plan.json'),flush=True)
elif a.action=='run':
    run(out)
else:
    active.save(a.output,summarize(out))

