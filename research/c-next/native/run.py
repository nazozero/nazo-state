#!/usr/bin/env python3
"""Frozen short measurements with original #83 driver and separate diagnostic runs."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import resource
import statistics
import subprocess
import sys
import time

ROOT=Path('/workspace/nazo-c-next-native')
PREV=Path('/workspace/nazo-stage83-native')
CPU=[182,184,186,188,183]
sys.path.insert(0,str(ROOT/'source/acceptance'))
import verify

def sha(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f,'sha256').hexdigest()

def read(path):
    return json.loads(path.read_text())

def write(path,data):
    with path.open('x') as f:
        json.dump(data,f,indent=2,allow_nan=False)
        f.write('\n')

def freeze(out):
    out.mkdir(exist_ok=False)
    current=ROOT/'build/release/acceptance-closed'
    old=PREV/'build-active/release/acceptance-closed'
    arms={
      'stock':('nazo',256,old),
      'vec':('nazo',256,current),
      'bulk':('nazo-bulk',256,current),
      'inline':('nazo-inline',256,current),
      'kevy256':('kevy',256,current),
      'kevy1':('kevy',1,current),
    }
    old_build=read(PREV/'build-active/acceptance-build.json')
    assert sha(old)==old_build['binaries']['acceptance-closed']['sha256']
    assert read(ROOT/'format-check.json')['wal_equal']
    assert set(CPU)<=os.sched_getaffinity(0)
    rows=[]
    def panel(name,work,mode,workers,payload,reps,refs,modes,diag=False):
        keys=1024 if mode=='durable' else 65536
        for rep in range(reps):
            for phase in modes if rep%2==0 else modes[::-1]:
                rotated=(rep+(phase=='latency'))%len(refs)
                order=refs[rotated:]+refs[:rotated]
                for arm in order:
                    engine,shards,binary=arms[arm]
                    rid=f'{name}-{phase}-r{rep}-{arm}'
                    d=out/'runs'/rid/'data'
                    seconds=.6 if diag else 2.5 if mode=='durable' and phase=='latency' else 1.0
                    args=['taskset','-c',','.join(map(str,CPU)),str(binary),
                          '--engine',engine,'--workload',work,'--mode',mode,'--pass',phase,
                          '--threads',str(workers),'--shards',str(shards),'--keys',str(keys),
                          '--payload',str(payload),'--sample-every','16','--seconds',str(seconds),
                          '--warmup','.25','--seed',str(0x42f10000+rep),'--pipeline','1','--io-threads','1',
                          '--directory',str(d)]
                    rows.append(dict(id=rid,suite='c-next-native',cell=name,arm=arm,engine=engine,rep=rep,
                             work=work,durability=mode,workers=workers,payload=payload,shards=shards,
                             keys=keys,pass_name=phase,seconds=seconds,warmup=.25,pipeline=1,io_threads=1,
                             seed=0x42f10000+rep,diagnostic=diag,argv=args))
    panel('sync4','changing_write','durable',4,4096,5,['stock','vec','bulk','kevy256','kevy1'],['throughput','latency'])
    panel('sync1','changing_write','durable',1,4096,3,['vec','bulk','kevy256','kevy1'],['throughput'])
    panel('read1','read','memory',1,64,5,['vec','inline'],['throughput','latency'])
    panel('write4','changing_write','memory',4,64,5,['vec','inline'],['throughput','latency'])
    panel('count4','changing_write','durable',4,4096,3,['vec','bulk','kevy256','kevy1'],['throughput'],True)
    panel('count-write4','changing_write','memory',4,64,1,['vec','inline'],['throughput'],True)
    src=ROOT/'source'
    manifest=dict(schema='cnext-native-study-v1',base='ce9613752e4dcde5eaca050302e612e53300a7e2',
                  rows=rows,cpus=CPU,old_build_receipt=old_build,
                  build_argv=['cargo','+1.100.0','build','--locked','--offline','--release','--manifest-path',
                              'acceptance/Cargo.toml','--bin','acceptance-closed','--target-dir',str(ROOT/'build')],
                  scope='confirmed success only; excluded hardware exclusivity, ACK-failure comparison and power-loss equivalence',
                  environment=dict(uname=list(os.uname()),proc_cgroup=Path('/proc/self/cgroup').read_text()),
                  source_files={str(p.relative_to(src)):sha(p) for p in sorted(
                      list((src/'src').glob('*.rs'))+list((src/'acceptance/closed').glob('*.rs'))+
                      [src/'Cargo.lock',src/'Cargo.toml',src/'acceptance/Cargo.toml',src/'acceptance/Cargo.lock',
                       src/'acceptance/verify.py',src/'docs/convergence/source-manifest.json'])},
                  probe=dict(path=str(ROOT/'probe.so'),sha256=sha(ROOT/'probe.so')),
                  patch_sha256=sha(ROOT/'adapter.patch'),
                  binaries={k:sha(p) for k,p in [('study',current),('stock',old)]},
                  toolchain=(ROOT/'toolchain.txt').read_text())
    write(out/'plan.json',manifest)
    print('frozen',len(rows),sha(out/'plan.json'),flush=True)

def run(out):
    path=out/'plan.json'
    plan=read(path)
    digest=sha(path)
    assert not os.environ.get('LD_PRELOAD')
    lock=Path('/tmp/nazo-state-round5-timing.lock')
    with (out/'reruns.jsonl').open('x') as index,lock.open('a') as gate:
        for row in plan['rows']:
            dest=out/'runs'/row['id']
            expected=plan['binaries']['stock' if row['arm']=='stock' else 'study']
            entry={k:v for k,v in row.items() if k!='argv'}
            entry.update(elf_sha256=expected,status='failed',plan_sha256=digest)
            fcntl.flock(gate,fcntl.LOCK_EX)
            try:
                assert sha(path)==digest and sha(Path(row['argv'][3]))==expected
                dest.mkdir(parents=True,exist_ok=False)
                write(dest/'attempt.json',entry)
                env=os.environ.copy()
                if row['diagnostic']:
                    lib=Path(plan['probe']['path'])
                    assert sha(lib)==plan['probe']['sha256']
                    env['LD_PRELOAD']=str(lib)
                start=time.monotonic_ns()
                a=resource.getrusage(resource.RUSAGE_CHILDREN)
                with (dest/'stdout.json').open('xb') as output,(dest/'stderr').open('xb') as log:
                    child=subprocess.run(row['argv'],env=env,stdout=output,stderr=log,timeout=300)
                b=resource.getrusage(resource.RUSAGE_CHILDREN)
                elapsed=time.monotonic_ns()-start
                assert child.returncode==0,child.returncode
                assert sha(Path(row['argv'][3]))==expected
                raw=read(dest/'stdout.json')
                checked=verify.check_output(row,[raw],len(plan['cpus']))
                assert not checked['errors'],checked
                measured=raw['result']['measurement']
                stat=dict(lifecycle_cpu_ns=round((b.ru_utime+b.ru_stime-a.ru_utime-a.ru_stime)*1e9),
                          lifecycle_wall_ns=elapsed,window_ns=measured['process_cpu_wall_window_ns'],
                          aggregate_sample_count=measured['latency']['samples'],
                          roles={r:{k:measured[r][k] for k in ['samples','p95_ns','p99_ns','p999_ns']}
                                 for r in ['read_latency','write_latency']},
                          rss_pss=dict(populated=raw['result']['populated_client'],start=measured['client_before'],
                                       end=measured['client_after'],sampled_peak=measured['total_sampled_peak']),
                          measures=checked['metrics'],qualifiers=checked['blockers'],
                          final_oracle=raw['result']['oracle'],
                          reopen=raw['result'].get('clean_reopen_oracle'),
                          storage=raw['result'].get('effective_configuration'))
                if row['diagnostic']:
                    lines=[ln.removeprefix('CNEXT_COUNTS ') for ln in (dest/'stderr').read_text().splitlines() if ln.startswith('CNEXT_COUNTS ')]
                    assert len(lines)==1
                    counts=json.loads(lines[0])
                    assert counts['errors']==0 and counts['fd_overflow']==0
                    stat['diag_counts']=counts
                entry.update(stat,status='recorded')
            except (RuntimeError,AssertionError,KeyError,ValueError,OSError,subprocess.TimeoutExpired) as e:
                entry['failure']=str(e)
            finally:
                fcntl.flock(gate,fcntl.LOCK_UN)
            entry['raw_sha256']=sha(dest/'stdout.json') if (dest/'stdout.json').exists() else None
            entry['stderr_sha256']=sha(dest/'stderr') if (dest/'stderr').exists() else None
            write(dest/'receipt.json',entry)
            index.write(json.dumps(entry,separators=(',',':'),allow_nan=False)+'\n')
            index.flush()
            print(row['id'],entry['status'],flush=True)
    assert all(sha(ROOT/'source'/k)==v for k,v in plan['source_files'].items())

def table(out):
    rs=[json.loads(l) for l in (out/'reruns.jsonl').read_text().splitlines()]
    plan=read(out/'plan.json')
    assert len(rs)==len(plan['rows'])
    assert all(r['plan_sha256']==sha(out/'plan.json') for r in rs)
    assert [r['id'] for r in rs]==[r['id'] for r in plan['rows']]
    for r in rs:
        d=out/'runs'/r['id']
        assert sha(d/'stdout.json')==r['raw_sha256']
        assert sha(d/'stderr')==r['stderr_sha256']
        if r['status']=='recorded':
            assert not verify.check_output(r,[read(d/'stdout.json')],len(plan['cpus']))['errors']
    packs={}
    for r in rs:
        if r['status']=='recorded':packs.setdefault((r['cell'],r['pass_name']),{}).setdefault(r['rep'],{})[r['arm']]=r
    ms=['throughput','cpu_ns_per_op','rss_kib','pss_kib','p95_ns','p99_ns','p999_ns']
    result=[]
    for (cell,phase),group in packs.items():
        arms=sorted({a for g in group.values() for a in g})
        reference='vec'
        absval={}
        pair={}
        for a in arms:
            def sample(metric):return [g[a]['measures'].get(metric) for g in group.values() if a in g and g[a]['measures'].get(metric) is not None]
            def record(v):return {'median':statistics.median(v),'min':min(v),'max':max(v),'n':len(v)} if v else None
            absval[a]={m:record(sample(m)) for m in ms}
            if a==reference:continue
            p={}
            for m in ms:
                vals=[g[a]['measures'][m]/g[reference]['measures'][m] for g in group.values()
                      if a in g and reference in g and g[a]['measures'].get(m) is not None and g[reference]['measures'].get(m) not in (None,0)]
                p[m]=record(vals)
                if p[m]:p[m]['favorable']=sum(x>1 if m=='throughput' else x<1 for x in vals)
            pair[a]=p
        result.append(dict(cell=cell,pass_name=phase,arm_medians=absval,pairs_vs_vec=pair))
    write(out/'summary.json',dict(schema='cnext-native-summary-v1',rows=len(rs),failed=[r['id'] for r in rs if r['status']!='recorded'],records=result))
    print('summarized',len(rs),sum(r['status']!='recorded' for r in rs),flush=True)

if __name__=='__main__':
    p=argparse.ArgumentParser()
    p.add_argument('verb',choices=['freeze','run','table'])
    p.add_argument('out',type=Path)
    a=p.parse_args()
    globals()[a.verb](a.out.resolve())

