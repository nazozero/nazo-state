#!/usr/bin/env python3
"""Stage 83 fixed-work supplement using #71's original checked public-API harness."""
import fcntl
import hashlib
import itertools
import math
import json
import os
from pathlib import Path
import resource
import subprocess
import sys
import time

ROOT=Path('/workspace/nazo-stage83-native')
LOCK=Path('/tmp/nazo-state-round5-timing.lock')
OUT=ROOT/'interfaces'
CPU=[182,184,186,188,183]
ARMS=['candidate','af3f425','kevy-7.0.0']
sha=lambda p:hashlib.file_digest(p.open('rb'),'sha256').hexdigest()
expected={'iface.rs':'5fc5aee9544af37508920569fb871873cef4d980bf2b8b1b8fafcbbdf2157d09',
          'adapter.rs':'917aa6de8413799f909f6245385419be881506a0eaf7359b2aac7f2aba667577',
          'wire.rs':'db24546c9f408813a42787085eeb1257088c739a37e38ff5326556b69ed6fffc'}

def prepare():
    rows=[]
    roots={'candidate':ROOT/'build-if-active/release/interfaces',
           'af3f425':ROOT/'build-if-base/release/interfaces'}
    identities={name:{'binary':str(p),'sha256':sha(p)} for name,p in roots.items()}
    identities['kevy-7.0.0']=identities['candidate']
    assert dict((n,sha(ROOT/'if-input'/n)) for n in expected)==expected
    matrix=[('insert',4),('delete',4),('getdel',4),('exists',1),('incr',4),('ttlset',4),('renew',4),('mget4',4)]
    for cell,(work,threads) in enumerate(matrix):
        finite=work in ('insert','delete','getdel')
        keys=524288 if finite else 65536
        n=keys if finite else 1310720
        for rep in range(5):
            for mode in (['rate','tail'] if rep%2==0 else ['tail','rate']):
                order=list(itertools.permutations(ARMS))[(cell+rep+(3 if mode=='tail' else 0))%6]
                sample=0 if mode=='rate' else 4 if finite else 8
                for arm in order:
                    engine='kevy' if arm.startswith('kevy') else 'nazo'
                    rid=f'iface-{cell:02d}-{mode}-r{rep}-{arm}'
                    argv=['taskset','-c',','.join(map(str,CPU)),identities[arm]['binary'],engine,
                          work,str(threads),str(keys),'64',str(n//threads),str(sample),'uniform',
                          str(0x66f000+rep),','.join(map(str,CPU[:threads])),'256','-','0']
                    rows.append(dict(id=rid,cell=cell,arm=arm,mode=mode,rep=rep,work=work,
                                     threads=threads,keys=keys,payload=64,sample=sample,n=n,argv=argv))
    buildinfo=dict()
    for name,site in [('candidate','active'),('af3f425','base')]:
        path=ROOT/('if-'+site)
        buildinfo[name]={'core_commit':(path/'source-id.txt').read_text().strip(),
            'lock_sha256':sha(path/'acceptance/Cargo.lock'),'manifest_sha256':sha(path/'acceptance/Cargo.toml'),
            'resources_sha256':sha(path/'acceptance/closed/resources.rs'),
            'core_sources':{str(p.relative_to(path)):sha(p) for p in sorted((path/'src').glob('*.rs'))},
            'argv':['cargo','+1.100.0','build','--offline','--locked','--release','--manifest-path',
                    str(path/'acceptance/Cargo.toml'),'--bin','interfaces','--target-dir',str(ROOT/('build-if-'+site))]}
    plan=dict(schema='stage83-fixed-interface-v1',rows=rows,program=identities,source_inputs=expected,
              builds=buildinfo,cpus=CPU,coarse_maintenance='none in this short in-memory harness',
              thresholds='same criteria.json sample count and five independent repetitions',
              known_semantics={'incr':'Nazo typed i64 update vs Kevy byte/string parsing; deployment API capability, not identical native value representation',
              'mget4':'four independent borrowed reads, no concurrent writers; neither a write-interleaving nor unified-snapshot claim',
              'ttl':'successful safely live long deadlines, no expiry precision or sweep equivalence',
              'getdel':'verified old payload and absence; DELETE only verifies presence and absence'})
    OUT.mkdir(exist_ok=False)
    with (OUT/'plan.json').open('x') as f:json.dump(plan,f,indent=2);f.write('\n')
    return plan

def audith(h,n):
    assert h['samples']==n and sum(c for _,c in h['bins'])==n
    for q,k in [(.95,'p95'),(.99,'p99'),(.999,'p999')]:
        if not n or (k=='p999' and n<100000):assert h[k] is None;continue
        rank=max(1,math.ceil(n*q));seen=0
        for u,c in h['bins']:
            seen+=c
            if seen>=rank:
                assert h[k]==u,(k,n,h[k],u)
                break
        else:raise ValueError('unreachable quantile')

def collect(plan):
    assert set(CPU)<=os.sched_getaffinity(0)
    planfile=OUT/'plan.json'
    digest=sha(planfile)
    print(digest,flush=True)
    counter=0
    with (OUT/'compact.jsonl').open('x') as result,LOCK.open('a') as lock:
        for r in plan['rows']:
            dest=OUT/'runs'/r['id']
            row={k:r[k] for k in r if k!='argv'}
            with_lock=lambda op:fcntl.flock(lock,op)
            with_lock(fcntl.LOCK_EX)
            try:
                assert sha(planfile)==digest
                p=plan['program'][r['arm']]
                assert sha(Path(p['binary']))==p['sha256']
                dest.mkdir(parents=True,exist_ok=False)
                (dest/'attempt.json').write_text(json.dumps(row|{'plan_sha':digest})+'\n')
                start=time.monotonic_ns()
                before=resource.getrusage(resource.RUSAGE_CHILDREN)
                with (dest/'raw.json').open('xb') as f,(dest/'stderr').open('xb') as e:
                    run=subprocess.run(r['argv'],stdout=f,stderr=e,timeout=300)
                after=resource.getrusage(resource.RUSAGE_CHILDREN)
                life_ns=time.monotonic_ns()-start
                assert sha(Path(p['binary']))==p['sha256']
                assert run.returncode==0,(run.returncode,(dest/'stderr').read_text()[-500:])
                a=json.loads((dest/'raw.json').read_text())
                assert a['oracle_passed'] and a['errors']==0 and a['operations']==r['n']
                assert a['peak']['rss_kib'] and a['peak']['pss_kib']
                assert (a['work'],a['threads'],a['keys'],a['bytes'],a['sample_every'])==(r['work'],r['threads'],r['keys'],r['payload'],r['sample'])
                n=r['n']//r['sample'] if r['sample'] else 0
                audith(a['api'],n);audith(a['request'],n)
                row.update(status='recorded',throughput=r['n']*1e9/a['wall_ns'],
                           cpu_ns_per_op=a['cpu_ns']/r['n'],rss_kib=a['peak']['rss_kib'],pss_kib=a['peak']['pss_kib'],
                           samples=n,wall_ns=a['wall_ns'],cpu_ns=a['cpu_ns'],
                           errors=a['errors'],oracle_keys=a['oracle_keys'],keys_per_op=a['keys_per_op'],
                           lifecycle_ns=life_ns,lifecycle_cpu_ns=round((after.ru_utime+after.ru_stime-before.ru_utime-before.ru_stime)*1e9),
                           elf_sha256=p['sha256'],raw_sha256=sha(dest/'raw.json'))
                for k in ['p95','p99','p999']:
                    row[k+'_ns']=a['api'][k];row['request_'+k+'_ns']=a['request'][k]
            except (OSError,ValueError,AssertionError,KeyError,subprocess.TimeoutExpired) as error:
                row.update(status='failed',failure=repr(error))
            finally:
                with_lock(fcntl.LOCK_UN)
            result.write(json.dumps(row,separators=(',',':'))+'\n');result.flush()
            if row['status']=='failed': print(r['id'],row['failure'],file=sys.stderr,flush=True)
            counter+=1
            if counter%30==0:print(f'{counter}/{len(plan["rows"])}',flush=True)

if __name__=='__main__':
    collect(prepare())

