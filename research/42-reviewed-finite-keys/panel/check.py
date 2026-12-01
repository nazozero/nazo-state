#!/usr/bin/env python3
"""Verify paired reductions and the planned process set independently of run.py."""
import argparse
import csv
import hashlib
import json
import math
import statistics
from collections import Counter
from pathlib import Path

def read(path):
    with path.open(newline='') as f:
        return list(csv.DictReader(f))

def verify(out, raw):
    plan = json.loads((out/'plan.json').read_text())
    rows = read(out/'rows.csv')
    compare_keys = lambda data: [(int(v['round']),v['cell'],v['arm'],int(v['slot'])) for v in data]
    assert len(rows)==76 and compare_keys(rows)==compare_keys(plan['plan'])
    data = {(v['cell'],int(v['round']),v['arm']):v for v in rows}
    assert len(data)==len(rows)
    tails = 0
    for v in rows:
        cell, arm, rnd = v['cell'],v['arm'],v['round']
        driver = 'open' if cell=='tx20-open' else 'closed'
        variant = 'B' if arm=='B2' else arm
        assert v['elf_sha256']==plan['elf_sha256'][f'{variant}-{driver}']
        assert int(v['errors'])==0
        raw_file=raw/f'r{rnd}-{cell}-{arm}.json'
        assert hashlib.sha256(raw_file.read_bytes()).hexdigest()==v['sha256']
        if driver=='closed':
            assert int(v['verified_keys'])==65536
        else:
            assert int(v['ops'])==750000 and int(v['transactions'])+int(v['reads'])==750000
        for k,value in v.items():
            if value and k.endswith('p999_ns'):
                prefix=k.removesuffix('p999_ns')
                assert 0<=int(v[prefix+'p95_ns'])<=int(v[prefix+'p99_ns'])<=int(value)
                assert int(v[prefix+'samples'])>=100000
                tails+=1
    summaries=read(out/'paired.csv')
    for row in summaries:
        arm,ref=row['comparison'].split('/')
        key,cell=row['metric'],row['cell']
        ratios=[]
        for rnd in range(4):
            a,b=data[cell,rnd,arm],data[cell,rnd,ref]
            if key=='cpu_ns_op' and (a['cpu_qualified']!='True' or b['cpu_qualified']!='True'):
                continue
            vb=float(b[key])
            if vb>0:
                ratios.append(float(a[key])/vb)
        assert len(ratios)==int(row['pairs'])
        assert sum(x<1 for x in ratios)==int(row['lower'])
        assert sum(x==1 for x in ratios)==int(row['equal'])
        for k,func in [('minimum',min),('maximum',max),('median',statistics.median)]:
            assert math.isclose(float(row[k]),func(ratios),rel_tol=1e-13)
    summary=json.loads((out/'summary.json').read_text())
    assert summary['operations']==sum(int(v['ops']) for v in rows)
    assert summary['open_cpu_qualified']==sum(v['cpu_qualified']=='True' and v['cell']=='tx20-open' for v in rows)
    return dict(processes=len(rows),cells=dict(Counter(v['cell'] for v in rows)),operations=summary['operations'],
                eligible_process_role_boundary_tail_distributions=tails,pairwise_summaries_checked=len(summaries),
                independent_verification='full schedule, every stdout SHA, qualified per-process tails, all paired median/range/count reductions')

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('results',type=Path)
    p.add_argument('raw',type=Path)
    a=p.parse_args()
    print(json.dumps(verify(a.results,a.raw),indent=2))
