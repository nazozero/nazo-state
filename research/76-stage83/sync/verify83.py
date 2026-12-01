#!/usr/bin/env python3
"""Verify exact row registration, counts, process identities, and metric arithmetic."""
import hashlib
import json
import math
from pathlib import Path

root=Path(__file__).resolve().parent
def digest(p):
    return hashlib.file_digest(p.open('rb'),'sha256').hexdigest()
def load(p):
    return json.loads(p.read_text())
files=[('reads-v2',80),('pipeline-tail',20),('sync',80)]
for name,expected in files:
    pp=root/(name+'-plan.json')
    rp=root/(name+'.jsonl')
    plan=load(pp)
    prereg=plan['rows']
    raw=[json.loads(line) for line in rp.read_text().splitlines() if line]
    assert len(prereg)==len(raw)==expected,(name,len(raw),expected)
    assert len({r['id'] for r in raw})==expected
    assert plan['source']['candidate']['commit']=='ce9613752e4dcde5eaca050302e612e53300a7e2'
    assert plan['source']['baseline']['commit']=='fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746'
    assert plan['files']['wire83.py']==digest(root/'wire83.py')
    if name=='pipeline-tail':
        assert plan['files']['plan-pipeline83.py']==digest(root/'plan-pipeline83.py')
    for planned,r in zip(prereg,raw):
        assert all(r[k]==v for k,v in planned.items()),r['id']
        assert r['plan_sha256']==digest(pp)
        assert r['elf_sha256']==plan['binaries'][r['arm']]['sha256']
        assert r['status']=='recorded' and r['errors']==0 and r['completed']==r['ops']
        assert r['combined_cpu_ns']==r['server_cpu_ns']+r['client_cpu_ns']
        assert r['total_lifecycle_cpu_ns']==r['server_lifecycle_cpu_ns']+r['client_lifecycle_cpu_ns']
        assert math.isclose(r['ops']/r['elapsed_ns']*1e9,r['throughput'])
        q=r['metrics'];n=r['ops']//r['depth'] if r['pass_name']=='latency' else 0
        assert q['samples']==n
        assert (q['p999_ns'] is not None)==(n>=100000)
        assert (q['p95_ns'] is not None)==(q['p99_ns'] is not None)==(n>0)
        if n:
            assert 0<q['p95_ns']<=q['p99_ns']
        assert r['live_oracle_keys']==(64 if r['key_count']==128 else r['key_count'])
        if name=='sync':
            assert r['reopen_oracle_keys']==r['key_count']
            if r['arm'] in ('redis','valkey'):
                assert r['config']==plan['config']
        assert all(r['memory'][k]>0 for k in ['server_rss_kib','server_pss_kib','combined_rss_kib','combined_pss_kib'])
        assert r['memory_observations']>=2
    print(name, len(raw), 'verified')
