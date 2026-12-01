#!/usr/bin/env python3
"""Stage 83 native subset using the frozen acceptance-closed binary and verifier."""
import argparse
import hashlib
import importlib.util
import itertools
import json
import os
from pathlib import Path
import resource
import sys

root = Path('/workspace/nazo-stage83-native')
cpus = [182,184,186,188,183]
sha = lambda path: hashlib.sha256(path.read_bytes()).hexdigest()

def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    obj = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(obj)
    return obj

active = module('active_accept', root/'active/acceptance/accept.py')
baseline = module('base_accept', root/'baseline/acceptance/accept.py')
sys.path.insert(0, str(root/'active/acceptance'))
import verify

def freeze(out):
    out.mkdir(exist_ok=False)
    builds = {name: json.loads((root/path/'acceptance-build.json').read_text()) for name,path in
              [('candidate','build-active'),('af3f425','build-base')]}
    assert builds['candidate']['git_head'] == 'ce9613752e4dcde5eaca050302e612e53300a7e2'
    assert builds['af3f425']['git_head'] == 'af3f425c13d345e168eddb91dec60ee53baee237'
    assert not any(x['git_status'] for x in builds.values())
    assert builds['candidate']['registry'] == builds['af3f425']['registry']
    assert all(builds['candidate']['sources'][p] == v for p,v in builds['af3f425']['sources'].items()
               if p.startswith('acceptance/'))
    assert set(cpus) <= os.sched_getaffinity(0)
    cells = [
        ('read',1,64), ('read',4,64), ('miss',1,64), ('changing_write',1,64),
        ('mixed20',4,64), ('mixed50',4,64), ('changing_write',4,64),
        ('ttl_read',1,64), ('churn',4,64), ('tx2',1,64), ('tx2',4,64),
        ('read',4,4096), ('changing_write',4,4096), ('mixed50',4,4096),
    ]
    durable = [('changing_write',1,64), ('changing_write',4,4096)]
    rows = []
    order = list(itertools.permutations(('candidate','af3f425','kevy-7.0.0')))
    for j,(work,workers,payload) in enumerate(cells+durable):
        mode = 'memory' if j < len(cells) else 'durable'
        keys = 65536 if mode == 'memory' else 1024
        for rep in range(5):
            passes = ['throughput','latency']
            if rep % 2: passes.reverse()
            for ph in passes:
                # Fixed short stage window, separately preregistered from the U campaign.
                seconds = 1.0 if mode == 'memory' or ph == 'throughput' else 2.5
                warmup = .25
                k = (rep+j+(3 if ph=='latency' else 0)) % len(order)
                seed = 0x42F10000 + rep
                for arm in order[k]:
                    engine = 'kevy' if arm.startswith('kevy') else 'nazo'
                    build = builds['af3f425' if arm=='af3f425' else 'candidate']
                    run_id = f'native-{j:02d}-{ph}-r{rep}-{arm}'
                    dest = out/'runs'/run_id
                    argv = ['taskset','-c',','.join(map(str,cpus)),build['binaries']['acceptance-closed']['path'],
                            '--engine',engine,'--workload',work,'--mode',mode,'--pass',ph,
                            '--threads',str(workers),'--shards','256','--keys',str(keys),'--payload',str(payload),
                            '--sample-every','16','--seconds',str(seconds),'--warmup',str(warmup),
                            '--seed',str(seed),'--pipeline','1','--io-threads','1','--directory',str(dest/'data')]
                    rows.append(dict(id=run_id,suite='stage83-native',cell=j,rep=rep,arm=arm,
                                     engine=engine,work=work,workers=workers,pass_name=ph,keys=keys,
                                     payload=payload,shards=256,pipeline=1,io_threads=1,durability=mode,
                                     seconds=seconds,warmup=warmup,rate=15000,seed=seed,
                                     argv=argv,directory=str(dest),timeout_seconds=300))
    manifest = dict(schema='stage83-native-plan-v1',builds=builds,cpus=cpus,rows=rows,
                    created_environment=active.environment(),
                    criteria=json.loads((root/'active/acceptance/criteria.json').read_text()),
                    policy={'fixed_stage_exposure':'1s measurement, .25s warmup; 2.5s durable tail',
                            'independent_repetitions':5,'throughput_and_latency_are_separate':True,
                            'no_same_id_retry':True,'p999_min_population_per_role':100000,
                            'hardware_exclusivity':'unknown','durable_ack_crash':'separate and not certified here'})
    active.save(out/'plan.json',manifest)
    print(json.dumps({'plan':str(out/'plan.json'),'sha':sha(out/'plan.json'),'jobs':len(rows)},separators=(',',':')),flush=True)

def run(out):
    plan_path = out/'plan.json'
    plan = json.loads(plan_path.read_text())
    plan_sha = sha(plan_path)
    failed = 0
    env_controls = ['AUDIT_STEPS','AUDIT_CPUS','RUSTFLAGS','LD_PRELOAD','RUSTC_BOOTSTRAP']
    assert all(not os.environ.get(k) for k in env_controls)
    for r in plan['rows']:
        dest=Path(r['directory'])
        if dest.exists():
            raise RuntimeError('existing attempt; no retries: '+r['id'])
        is_base = r['arm']=='af3f425'
        official=baseline if is_base else active
        build=plan['builds']['af3f425' if is_base else 'candidate']
        with active.lock():
            assert sha(plan_path)==plan_sha
            receipt=official.execute(r,{'build':build,'servers':{},'cpus':plan['cpus']},plan_sha)
        failed += receipt['status']!='recorded'
        print(json.dumps({'id':r['id'],'status':receipt['status'],
                          'failure':receipt.get('failure'),'metrics':receipt.get('validation',{}).get('metrics',{})},
                         separators=(',',':')),flush=True)
    print(json.dumps({'complete':True,'failed':failed}),flush=True)

def summarize(out):
    plan_path=out/'plan.json'
    plan_sha=sha(plan_path)
    plan=json.loads(plan_path.read_text())
    import statistics
    measured=[]
    missing=[]
    faults=[]
    for row in plan['rows']:
        dest=Path(row['directory'])
        rec_path=dest/'receipt.json'
        if not rec_path.exists():
            missing.append(row['id'])
            continue
        receipt=json.loads(rec_path.read_text())
        entry={k:row[k] for k in ['id','cell','rep','arm','engine','work','workers','pass_name','payload','durability','keys','seconds']}
        entry['plan_sha256']=plan_sha
        entry['receipt_sha256']=sha(rec_path)
        entry['elf_sha256']=plan['builds']['af3f425' if row['arm']=='af3f425' else 'candidate']['binaries']['acceptance-closed']['sha256']
        entry['status']=receipt['status']
        try:
            assert receipt['row']==row and receipt['plan_sha256']==plan_sha
            for n,h in receipt['artifacts'].items(): assert sha(dest/n)==h,(dest/n)
            if receipt['status']!='recorded': raise RuntimeError(receipt.get('failure'))
            data=[json.loads(x) for x in (dest/'stdout.jsonl').read_text().splitlines() if x]
            checked=verify.check_output(row,data,len(plan['cpus']))
            if checked['errors']: raise RuntimeError(str(checked['errors']))
            assert checked==receipt['validation']
            entry.update(checked['metrics'])
            entry['notes']=checked['blockers']
            m=data[0]['result']['measurement']
            entry['roles']={role:{k:m[role][k] for k in ('samples','p95_ns','p99_ns','p999_ns')}
                            for role in ['latency','read_latency','write_latency']}
            entry['errors']=m['errors']
            entry['oracle']=data[0]['result']['oracle']
            entry['clean_reopen_oracle']=data[0]['result'].get('clean_reopen_oracle')
            entry['measure_seconds']=m['elapsed_seconds']
            entry['peak_sample']=m['total_sampled_peak']
            entry['workers_cpu_ns']=m['worker_cpu_ns']
            entry['cpu_window_ns']=m['process_cpu_wall_window_ns']
            entry['artifact_sha256']=receipt['artifacts']['stdout.jsonl']
        except (AssertionError,ValueError,KeyError,RuntimeError,OSError) as e:
            entry['validation_error']=str(e)
            faults.append(row['id'])
        measured.append(entry)

    metrics=['throughput','cpu_ns_per_op','rss_kib','pss_kib','p95_ns','p99_ns','p999_ns','read_p99_ns','write_p99_ns','read_p999_ns','write_p999_ns']
    group={}
    for row in measured:
        if 'validation_error' not in row:
            group.setdefault((row['cell'],row['pass_name']),{}).setdefault(row['rep'],{})[row['arm']]=row
    pairs=[]
    summary=[]
    for (cell,phase), rounds in group.items():
        for ref in ['af3f425','kevy-7.0.0']:
            results=[]
            for rep,g in rounds.items():
                if not {'candidate',ref} <= g.keys(): continue
                a=g['candidate']
                b=g[ref]
                record={k:a[k] for k in ['cell','pass_name','work','workers','payload','durability','rep']}
                record['ref']=ref
                for name in metrics:
                    x,y=a.get(name),b.get(name)
                    record[name]=x/y if x is not None and y not in (None,0) else None
                results.append(record)
            if not results: continue
            counts={}
            for name in metrics:
                vals=[r[name] for r in results if r[name] is not None]
                counts[name]={'median':statistics.median(vals),'min':min(vals),'max':max(vals),'n':len(vals),
                              'favorable':sum(x>1 if name=='throughput' else x<1 for x in vals)} if vals else None
            summary.append({k:results[0][k] for k in ['cell','pass_name','work','workers','payload','durability','ref']} |
                           {'pair_count':len(results),'metrics':counts})
            pairs.extend(results)
    compact=dict(schema='stage83-native-summary-v1',plan_sha256=plan_sha,
                 planned=len(plan['rows']),recorded=len(measured),missing=missing,faults=faults,
                 raw=measured,pairs=pairs,summary=summary)
    return compact

if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('action',choices=['freeze','run','summarize'])
    p.add_argument('out',type=Path)
    p.add_argument('--output',type=Path)
    a=p.parse_args()
    if a.action=='freeze': freeze(a.out)
    elif a.action=='run': run(a.out)
    else:
        obj=summarize(a.out)
        if a.output: active.save(a.output,obj)
        else: print(json.dumps({k:obj[k] for k in ['planned','recorded','missing','faults','summary']},separators=(',',':')))

