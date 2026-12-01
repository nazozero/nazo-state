#!/usr/bin/env python3
"""Independent 21101 native DEL lifecycle plan and resource reconciliation."""
import hashlib
import gzip
import itertools
import json
import os
from pathlib import Path
import subprocess
import statistics as stats
import sys

ROOT=Path('/tmp/del-lifecycle-21101')
KEYS=208192
POLICIES=['hold','shrink','trim','drop','shrink-trim']
ARM=['pair','singles']
NAMES=['alloc_calls','alloc_b','zeroed_calls','zeroed_b','realloc_calls','realloc_old_b',
       'realloc_new_b','free_calls','free_b']

def sha(p):
    with p.open('rb') as f:
        return hashlib.file_digest(f,'sha256').hexdigest()

def expected_fixture():
    mask=(1<<64)-1
    def mix(x):
        x=((x^(x>>30))*0xbf58476d1ce4e5b9)&mask
        x=((x^(x>>27))*0x94d049bb133111eb)&mask
        return x^(x>>31)
    h=hashlib.sha256()
    block=bytearray()
    for i in range(KEYS):
        j=i.to_bytes(8,'little')
        block+=b'nazo-key'+j
        r=mix(i^0x5041594c4f414431)
        vals=[]
        for _ in range(8):
            r=(r+0x9e3779b97f4a7c15)&mask
            vals.append(mix(r).to_bytes(8,'little'))
        block+=j+b''.join(vals[1:7])+bytes(8)
        if len(block)>=65536:
            h.update(block)
            block.clear()
    h.update(block)
    return h.hexdigest()

def verify_fixture():
    h=hashlib.sha256()
    size=0
    p=subprocess.Popen(['taskset','-c','0',str(ROOT/'probe'),'fixture'],stdout=subprocess.PIPE)
    while x:=p.stdout.read(1<<20):
        size+=len(x)
        h.update(x)
    assert p.wait()==0
    expected=expected_fixture()
    assert size==KEYS*80 and h.hexdigest()==expected
    return {'bytes':size,'fixture_sha256':expected,'key_bytes':16,'value_bytes':64,
            'keys':KEYS,'load_order':'sequential key index',
            'delete_order':'increasing batch id; legal round-robin merge of the four original worker strands',
            'nuance':'original interconnection total order was unrecorded'}

def freeze(out):
    out.mkdir(exist_ok=False)
    plan=[]
    for channel,reps in [('timing',5),('alloc',3),('dropcounts',1)]:
        policies=POLICIES if channel!='dropcounts' else ['hold']
        for rep in range(reps):
            order=policies[rep%len(policies):]+policies[:rep%len(policies)]
            for j,policy in enumerate(order):
                arms=ARM if (rep+j)%2==0 else ARM[::-1]
                for arm in arms:
                    plan.append(dict(id=f'{channel}-{rep}-{policy}-{arm}',rep=rep,policy=policy,arm=arm,channel=channel,
                       cmd=['taskset','-c','0',str(ROOT/'probe'),arm,policy,channel]))
    assert len(plan)==82
    fixture=verify_fixture()
    plan_body=dict(schema='21101-native-v1',base='726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63',
                   fixture=fixture,warm_groups=4096,measured_groups=100000,shards=64,hash='default RandomState',
                   benchmark_cpu=0,controller_cpu=1,build_profile='locked release thin LTO, one codegen unit',
                   elf_sha256=sha(ROOT/'probe'), source_sha256=sha(ROOT/'probe.rs'),
                   observation_patch_sha256=sha(ROOT/'evidence/observation.patch'),rows=plan,
                   measurement_note='same ELF toggles counters. Timing and allocation modes not pooled.')
    (out/'plan.json').write_text(json.dumps(plan_body,indent=2)+'\n')
    print('freeze',sha(out/'plan.json'),len(plan),fixture['fixture_sha256'],flush=True)

def validate(raw,row):
    samples={r['stage']:r for r in raw if r['type']=='sample'}
    phases={r['name']:r for r in raw if r['type']=='phase'}
    alloc={r['name']:r for r in raw if r['type']=='alloc'}
    assert raw[0]==dict(type='identity',variant=row['arm'],policy=row['policy'],channel=row['channel'])
    assert raw[-1]['oracle_keys']==KEYS and raw[-1]['alive']
    assert set(samples)=={'ready','new','prefill','warmup','delete25','delete50','delete75','delete100',
                          'after_oracle','immediate','idle200','idle1000'}
    assert sum(p['group_ops'] for k,p in phases.items() if k.startswith('delete'))==100000
    assert samples['new']['shard_box_b']==8192
    assert samples['prefill']['resident']==KEYS
    assert samples['prefill']['record_b']==72
    assert samples['warmup']['resident']==KEYS-2*4096
    for done in (25,50,75,100):
        s=samples[f'delete{done}']
        assert s['resident']==200000-2000*done and s['tables_allocated_b']==samples['prefill']['tables_allocated_b']
    assert len(alloc)==len(phases)
    measured={}
    for k in ['delete25','delete50','delete75','delete100']:
        for name,n in zip(NAMES,alloc[k]['counts']):measured[name]=measured.get(name,0)+n
    def net(counts):
        _,a,_,z,_,old,new,_,d=counts
        return a+z-old+new-d
    if row['channel']=='timing':
        assert all(not any(a['counts']) for a in alloc.values())
    else:
        assert net(alloc['new']['counts'])==samples['new']['shard_box_b']
        assert net(alloc['prefill']['counts'])==80*KEYS+samples['prefill']['tables_allocated_b']
        for k in ['warmup','delete25','delete50','delete75','delete100']:
            a=alloc[k]
            n=phases[k]['group_ops']
            assert net(a['counts'])==-160*n
            assert a['counts'][2:7]==[0]*5
            if row['arm']=='pair':
                assert a['counts'][0:2]==[6*n,368*n]
                assert a['alloc_layout_hist']==[[16,3*n],[48,n],[112,n],[160,n]]
                assert a['free_layout_hist']==[[16,5*n],[48,n],[64,2*n],[112,n],[160,n]]
            else:
                assert a['counts'][0:2]==[0,0]
                assert a['alloc_layout_hist']==[]
                assert a['free_layout_hist']==[[16,2*n],[64,2*n]]
        table_delta=samples['immediate']['tables_allocated_b']-samples['after_oracle']['tables_allocated_b']
        box_delta=samples['immediate']['shard_box_b']-samples['after_oracle']['shard_box_b']
        assert net(alloc['intervention']['counts'])==table_delta+box_delta
    if row['policy'] in ('shrink','drop','shrink-trim'):
        assert samples['idle1000']['tables_allocated_b']==0
    else:
        assert samples['idle1000']['tables_allocated_b']==samples['prefill']['tables_allocated_b']
    if row['channel']=='dropcounts':
        ss=samples['delete100']['object_counts']
        assert ss['created_key']==ss['dropped_key']==KEYS*(2 if row['arm']=='pair' else 1)
        assert ss['created_value']==ss['dropped_value']==KEYS
    shard_rows={s:{'data':r.pop('shards')} for s,r in samples.items()}
    for s,r in samples.items():
        parts=shard_rows[s]['data']
        assert len(parts)==64 and [sum(q[i] for q in parts) for i in range(3)]==[r['resident'],r['capacity'],r['tables_allocated_b']]
    cpu_ns=sum(v['cpu_ns'] for k,v in phases.items() if k.startswith('delete'))
    wall_ns=sum(v['wall_ns'] for k,v in phases.items() if k.startswith('delete'))
    return dict(samples=samples,phases=phases,allocations=alloc,measured_alloc=measured,
                cpu_ns_per_group=cpu_ns/100000,wall_ns_per_group=wall_ns/100000,
                intervention_status=raw[-1]['intervention_status']),shard_rows

def run(out):
    p=out/'plan.json'
    plan=json.loads(p.read_text())
    digest=sha(p)
    assert set(os.sched_getaffinity(0))=={1}
    dest=out/'attempts'
    dest.mkdir(exist_ok=False)
    with (out/'rounds.jsonl').open('x') as result,(out/'shards.jsonl').open('x') as shards:
        for row in plan['rows']:
            assert sha(p)==digest and sha(ROOT/'probe')==plan['elf_sha256']
            rawpath=dest/(row['id']+'.stdout')
            with rawpath.open('xb') as f:
                child=subprocess.run(row['cmd'],stdout=f,stderr=subprocess.PIPE,timeout=10)
            assert child.returncode==0,(row,child.stderr)
            raw=[json.loads(x) for x in rawpath.read_text().splitlines()]
            body,shape=validate(raw,row)
            result.write(json.dumps(row|body|{'raw_sha256':sha(rawpath),'plan_sha256':digest},separators=(',',':'))+'\n')
            result.flush()
            shards.write(json.dumps({'row':row['id'],'samples':shape},separators=(',',':'))+'\n')
            shards.flush()
            print(row['id'],round(body['cpu_ns_per_group']),flush=True)
    assert sha(ROOT/'probe')==plan['elf_sha256']

def stat(xs):
    return dict(median=stats.median(xs),minimum=min(xs),maximum=max(xs),n=len(xs))

def report(out):
    plan=json.loads((out/'plan.json').read_text())
    rows=[json.loads(l) for l in (out/'rounds.jsonl').read_text().splitlines()]
    assert len(rows)==len(plan['rows'])==82
    assert all(r['plan_sha256']==sha(out/'plan.json') for r in rows)
    timing=[r for r in rows if r['channel']=='timing']
    summaries=[]
    for arm,pol in itertools.product(ARM,POLICIES):
        rs=[r for r in timing if (r['arm'],r['policy'])==(arm,pol)]
        ns=[r['cpu_ns_per_group'] for r in rs]
        probe=dict(arm=arm,policy=pol,cpu_ns_per_group=stat(ns),wall_ns_per_group=stat([r['wall_ns_per_group'] for r in rs]),
                   intervention_cpu_ns=stat([r['phases']['intervention']['cpu_ns'] for r in rs]),
                   memory={})
        for stage in ('ready','prefill','warmup','delete25','delete50','delete75','delete100','after_oracle','immediate','idle200','idle1000'):
            probe['memory'][stage]={k:stat([r['samples'][stage][k] for r in rs]) for k in
                    ['resident','capacity','tables_allocated_b','shard_box_b','rss_kib','pss_kib','anonymous_kib']}
            probe['memory'][stage]['mallinfo2']={k:stat([r['samples'][stage]['mallinfo2'][k] for r in rs]) for k in
                    ['arena','uordblks','fordblks','hblkhd','hblks','keepcost']}
        summaries.append(probe)
    pairs=[]
    for pol in POLICIES:
        rs=[r for r in timing if r['policy']==pol]
        by={i:{r['arm']:r for r in rs if r['rep']==i} for i in range(5)}
        pairs.append(dict(policy=pol,delta_cpu_ns_per_group=stat([p['pair']['cpu_ns_per_group']-p['singles']['cpu_ns_per_group'] for p in by.values()]),
                          ratio_cpu=stat([p['pair']['cpu_ns_per_group']/p['singles']['cpu_ns_per_group'] for p in by.values()]),
                          delta_idle_pss_kib=stat([p['pair']['samples']['idle1000']['pss_kib']-p['singles']['samples']['idle1000']['pss_kib'] for p in by.values()])))
    group=dict(schema='21101-native-summary-v1',n=len(rows),fixture=plan['fixture'],policies=summaries,pairs=pairs)
    (out/'summary.json').write_text(json.dumps(group,separators=(',',':'))+'\n')
    print('audited native rows',len(rows),flush=True)

if __name__=='__main__':
    cmd,out=sys.argv[1],Path(sys.argv[2]).resolve()
    globals()[cmd](out)

