#!/usr/bin/env python3
"""Recompute marginal distributions and verify actual joint samples and raw counters."""
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path

ROOT=Path(__file__).resolve().parent
sha=lambda b:hashlib.sha256(b).hexdigest()

def load(path):return json.loads(path.read_text())

def histogram(d, expected):
    hist=d['histogram']
    assert all(isinstance(v,int) and v>=0 and isinstance(n,int) and n>0 for v,n in hist)
    assert all(hist[i][0]<hist[i+1][0] for i in range(len(hist)-1))
    assert sum(n for _,n in hist)==d['samples']==expected
    values=[v for v,n in hist for _ in range(n)]
    if expected:
        for field,num,den in [('p50_ns',1,2),('p95_ns',95,100),('p99_ns',99,100),('empirical_p999_ns',999,1000),('max_ns',1,1)]:
            assert d[field]==values[(expected*num+den-1)//den-1]
        assert d['p999_ns'] is None and d['p999_minimum_100k'] is False
    return values

def sched(worker):
    before,after=worker['scheduler_before'],worker['scheduler_after']
    if before['error'] is not None or after['error'] is not None:
        return {'available':False,'before':before,'after':after}
    b=list(map(int,before['raw'].split()));a=list(map(int,after['raw'].split()))
    assert len(a)==len(b)==3
    assert all(x>=y for x,y in zip(a,b))
    return {'available':True,'runtime_ns':a[0]-b[0],'runqueue_ns':a[1]-b[1],'timeslices':a[2]-b[2]}

fd=os.open('/tmp/nazo-state-round5-timing.lock',os.O_RDWR|os.O_CREAT,0o666)
try:
    fcntl.flock(fd,fcntl.LOCK_EX)
    plan=load(ROOT/'PLAN.json');state=load(ROOT/'STATE.json');build=load(ROOT/'BUILD.json')
    assert state['complete'] and len(state['jobs'])==len(plan['jobs'])==16
    assert state['plan_sha256']==sha((ROOT/'PLAN.json').read_bytes())
    assert state['build_sha256']==sha((ROOT/'BUILD.json').read_bytes())
    assert build['status']=='complete' and build['returncode']==0
    rows=[];total_samples=0;source_checks=0
    for job,receipt in zip(plan['jobs'],state['jobs'],strict=True):
        assert receipt==load(ROOT/job['name']/'RECEIPT.json')
        assert receipt['status']=='complete' and receipt['returncode']==0
        assert receipt['name']==job['name'] and receipt['argv']==job['argv']
        assert receipt['plan_sha256']==state['plan_sha256'] and receipt['build_sha256']==state['build_sha256']
        assert receipt['diagnostic_elf_sha256_before']==receipt['diagnostic_elf_sha256_after']==build['diagnostic_elf_sha256']
        for point in ['frozen_before','frozen_after']:
            assert receipt[point]['all_unchanged']
            source_checks+=1
        raw=gzip.decompress((ROOT/job['name']/'stdout.json.gz').read_bytes())
        assert len(raw)==receipt['raw_stdout_bytes'] and sha(raw)==receipt['raw_stdout_sha256']
        data=json.loads(raw)
        assert data['correct'] and data['phases']['timing_admissible'] is False
        assert data['operations']==job['expected_calls']==data['completed_reads']+data['completed_writes']
        assert data['completed_reads']==job['expected_read_calls'] and data['completed_writes']==job['expected_write_calls']
        assert data['backend']==job['backend'] and data['operation']==job['argv'][3] and data['pattern']==job['argv'][4]
        assert data['read_latency']['samples']==data['write_latency']['samples']==0
        assert len(data['workers'])==8 and data['coordinator_pin_ok']
        schedules=[];cpu=voluntary=involuntary=0
        for t,w in enumerate(data['workers']):
            assert w['thread']==t and w['cpu']==t+1 and w['pin_ok']
            assert w['cpu_after_ns']-w['cpu_before_ns']==w['cpu_ns']>=0
            assert w['switches_after'][0]-w['switches_before'][0]==w['voluntary_switches']>=0
            assert w['switches_after'][1]-w['switches_before'][1]==w['involuntary_switches']>=0
            cpu+=w['cpu_ns'];voluntary+=w['voluntary_switches'];involuntary+=w['involuntary_switches']
            schedules.append(sched(w))
        assert data['phase_cpu_after_ns']-data['phase_cpu_before_ns']==data['phase_cpu_ns']
        row={'job':job['name'],'repeat':job['repeat'],'case':job['case'],'backend':job['backend'],
             'completed_calls':data['operations'],'diagnostic_timing_only':True,
             'scheduler':{'all_raw_available':all(s['available'] for s in schedules),
                          'thread_cpu_ns_sum':cpu,'voluntary_switches_sum':voluntary,
                          'involuntary_switches_sum':involuntary,'voluntary_switches_per_call':voluntary/data['operations']},
             'roles':{}}
        if row['scheduler']['all_raw_available']:
            for field in ['runtime_ns','runqueue_ns','timeslices']:
                row['scheduler'][field+'_sum']=sum(s[field] for s in schedules)
        for role in ['read','write']:
            d=data['phases'][role];n=job['expected_sampled_roles'][role]
            assert d['samples']==n and d['missing_callback_samples']==0
            total_samples+=n
            margins={field:histogram(d[field],n) for field in ['pre_callback_ns','callback_ns','post_callback_ns','operation_wall_ns','operation_cpu_ns']}
            assert sum(margins['pre_callback_ns']) + sum(margins['callback_ns']) + sum(margins['post_callback_ns']) == sum(margins['operation_wall_ns'])
            joints=d['slowest_joint_samples']
            assert len(joints)==min(64,n)
            assert [j['wall_ns'] for j in joints]==list(reversed(margins['operation_wall_ns']))[:len(joints)]
            for j in joints:
                assert all(isinstance(j[field],int) and j[field]>=0 for field in ['pre_ns','callback_ns','post_ns','wall_ns','cpu_ns'])
                assert j['pre_ns']+j['callback_ns']+j['post_ns']==j['wall_ns']
            total_wall=sum(j['wall_ns'] for j in joints)
            phase_sums={field:sum(j[field] for j in joints) for field in ['pre_ns','callback_ns','post_ns']}
            assert sum(phase_sums.values())==total_wall
            row['roles'][role]={'sample_count':n,'joint_retained':len(joints),
                'slow_joint_wall_ns_sum':total_wall,
                'slow_joint_phase_ns_sum':phase_sums,
                'slow_joint_phase_share':{field:v/total_wall for field,v in phase_sums.items()},
                'slow_joint_pre_dominant_count':sum(j['pre_ns']>=max(j['callback_ns'],j['post_ns']) for j in joints),
                'slow_joint_pre_at_least_90_percent_count':sum(j['pre_ns']*10>=j['wall_ns']*9 for j in joints),
                'slowest_actual_joint':joints[0],
                'sampled_mean_ns':{field:sum(vals)/n for field,vals in margins.items()},
                'sampled_max_ns':{field:vals[-1] for field,vals in margins.items()},
                'no_qualified_p999':True}
        rows.append(row)
    result={'schema':1,'plan_sha256':state['plan_sha256'],'build_sha256':state['build_sha256'],
            'diagnostic_elf_sha256':build['diagnostic_elf_sha256'],'jobs_verified':len(rows),
            'completed_calls':sum(r['completed_calls'] for r in rows),'phase_samples':total_samples,
            'missing_callback_samples':0,'joint_samples_verified':sum(r['roles'][k]['joint_retained'] for r in rows for k in ['read','write']),
            'frozen_unchanged_receipts_verified':source_checks,
            'interpretation':'diagnostic only; 1/1024 systematic sampling can alias; actual top64 joint phase shares are not normal-performance quantiles; no exact blocked-time subtraction',
            'rows':rows}
    (ROOT/'ANALYSIS.json').write_text(json.dumps(result,indent=2)+'\n')
    print(json.dumps({k:v for k,v in result.items() if k!='rows'},indent=2))
    for r in rows:
        print(json.dumps({'job':r['job'],'pre_share_read':r['roles']['read']['slow_joint_phase_share']['pre_ns'],
                          'pre_share_write':r['roles']['write']['slow_joint_phase_share']['pre_ns'],
                          'voluntary_per_call':r['scheduler']['voluntary_switches_per_call'],
                          'runqueue_ms_sum':r['scheduler'].get('runqueue_ns_sum',0)/1e6}))
finally:
    os.close(fd)
