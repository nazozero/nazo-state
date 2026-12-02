"""Recalculate all 7 primary and observer diagnostics directly from the original stdout."""
from pathlib import Path
from itertools import accumulate
from math import ceil,isclose
from statistics import median
import csv,gzip,hashlib,json,sys

here=Path(__file__).resolve().parent
plan_file=here/'plan.json'
sha=lambda b:hashlib.sha256(b).hexdigest()
plan=json.loads(plan_file.read_text())
rows=[json.loads(l) for l in (here/'rounds.jsonl').read_text().splitlines()]
assert len(rows)==len(plan['jobs'])==24
samples={}
for row,job in zip(rows,plan['jobs'],strict=True):
    rep,arm,ob=(row[k] for k in ('repeat','arm','observer'))
    assert all(row[k]==job[k] for k in ('repeat','arm','observer','case','n'))
    assert row['plan_sha256']==sha(plan_file.read_bytes()) and row['elf_sha256']==plan['elf_sha256'][arm]
    assert (rep,arm,ob) not in samples and row['raw']==f'{rep+1}-{ob}-{arm}.json.gz'
    raw=(here/'raw'/row['raw']).read_bytes(); stdout=gzip.decompress(raw)
    assert sha(raw)==row['raw_sha256'] and sha(stdout)==row['original_stdout_sha256']
    out=json.loads(stdout)['result']; m=out['measurement']; n=row['n']
    workers=m['workers']; wall=max([m['maintenance_completion_seconds']]+[w['elapsed_seconds'] for w in workers])
    assert wall==m['elapsed_seconds'] and wall>.001 and m['maintenance_calls']==m['errors']==m['read_operations']==0
    assert m['write_operations']==m['operations']==n==sum(w['operations'] for w in workers)
    assert len(workers)==4 and all(w['operations']==n//4 for w in workers)
    assert m['server_cpu_ns'] is None and m['client_cpu_ns']==m['process_cpu_after_ns']-m['process_cpu_before_ns']
    v={'throughput':n/wall,'cpu_ns_op':m['client_cpu_ns']/n,**m['client_sampled_peak']}
    assert isclose(v['throughput'],m['operations_per_second']) and isclose(v['cpu_ns_op'],m['total_cpu_ns_per_operation'])
    assert out['oracle']['passed'] and out['oracle']['verified_keys']==65536 and out['warmup']['operations']==32768
    b=m['latency_hdr']['recorded_buckets']; w=b==m['write_latency_hdr']['recorded_buckets']
    assert w and sum(c for _,c in b)==m['latency']['samples']==(n if ob=='latency' else 0)
    assert m['read_latency']['samples']==0
    if ob=='latency':
        assert n>=100000 and all(x['latency']['samples']>=100000 for x in workers)
        cumulative=list(accumulate(c for _,c in b))
        for name,p in [('p95',.95),('p99',.99),('p999',.999)]:
            idx=next(i for i,c in enumerate(cumulative) if c>=ceil(p*n))
            v[name]=b[idx][0]; assert v[name]==m['latency'][name+'_ns']==m['write_latency'][name+'_ns']
    samples[(rep,arm,ob)]=v
for i in range(0,len(rows),2):
    a,b=rows[i],rows[i+1]
    assert a['repeat']==b['repeat'] and a['observer']==b['observer']
    assert a['n']==b['n'] and a['oracle']==b['oracle']
    assert a['finished_unix_ns']<=b['started_unix_ns']
fields=['observer','metric','primary','base_median','candidate_median','paired_median','min','max','adverse','outside_by_round','paired_median_outside','candidate_first_median','candidate_second_median']+[f'round_{i}' for i in range(1,7)]
writer=csv.DictWriter(sys.stdout,fieldnames=fields,lineterminator='\n');writer.writeheader()
for obs in ['throughput','latency']:
    for metric in samples[0,'base',obs]:
        b=[samples[i,'base',obs][metric] for i in range(6)]; c=[samples[i,'candidate',obs][metric] for i in range(6)]
        r=[y/x for x,y in zip(b,c)]
        lower=metric=='throughput'; bound=.95 if lower else (1.10 if metric in ('p95','p99','p999') else 1.05)
        unfavorable=lambda x,t: x<t if lower else x>t
        writer.writerow(dict(observer=obs,metric=metric,primary=obs=='throughput' or metric in ('p95','p99','p999'),base_median=median(b),candidate_median=median(c),paired_median=median(r),min=min(r),max=max(r),adverse=sum(unfavorable(x,1) for x in r),outside_by_round=' '.join(str(i+1) for i,x in enumerate(r) if unfavorable(x,bound)),paired_median_outside=unfavorable(median(r),bound),candidate_first_median=median(r[1::2]),candidate_second_median=median(r[::2]),**{f'round_{i+1}':x for i,x in enumerate(r)}))
