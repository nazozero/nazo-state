"""Summarize the original matrix without comparing an embedded call to TCP."""
import argparse,csv,hashlib,json,statistics
from collections import defaultdict
from pathlib import Path
p=argparse.ArgumentParser(description=__doc__)
p.add_argument('root',type=Path,nargs='+');p.add_argument('--out',required=True,type=Path)
a=p.parse_args();a.out.mkdir(parents=True,exist_ok=True)
rows=[];inventory=[];pairs=[]
for area in a.root:
    plan=json.loads((area/'plan.json').read_text())
    registered=hashlib.sha256((area/'plan.json').read_bytes()).hexdigest()
    good=fail=missing=0
    for r in plan['rows']:
        folder=area/'runs'/r['id']
        row={k:r[k] for k in ['suite','id','rep','engine','work','workers','pass_name','keys','payload','shards','pipeline','io_threads','durability','seconds','warmup','rate','seed']}
        if not (folder/'receipt.json').exists():
            row['status']='started without receipt' if folder.exists() else 'missing'
            missing+=1
        else:
            rec=json.loads((folder/'receipt.json').read_text())
            assert rec['id']==r['id'] and rec['plan_sha256']==registered
            v=rec.get('validation',{})
            if rec['status']!='recorded' or v.get('errors'):
                fail+=1;row.update(status='failed',failure=rec.get('failure'),errors=v.get('errors'))
            else:
                good+=1;row.update(status='recorded',**v['metrics'])
                row['qualification_notes']=v.get('blockers',[])
                if r['pass_name']!='observer':
                    out=json.loads((folder/'stdout.jsonl').read_text().splitlines()[-1])
                    if r['pass_name']=='open':
                        measurement=out['metrics']
                        for role in ('read','write'):
                            dist=measurement[role+'_latency']['arrival_to_finish'] or {}
                            row[role+'_p95_ns']=dist.get('p95_ns')
                            row[role+'_tail_samples']=dist.get('samples',0)
                        row['offered']=measurement['offered']
                        row['completed']=measurement['completed']
                    else:
                        measurement=out['result']['measurement']
                        for role in ('read','write'):
                            dist=measurement[role+'_latency']
                            row[role+'_p95_ns']=dist['p95_ns']
                            row[role+'_tail_samples']=dist['samples']
                        for who in ('client','server'):
                            info=measurement.get(who+'_after') or {}
                            row[who+'_cpu_ns']=measurement.get(who+'_cpu_ns')
                            row[who+'_final_rss_kib']=info.get('rss_kib')
                            row[who+'_final_pss_kib']=info.get('pss_kib')
                            row[who+'_lifetime_peak_rss_kib']=info.get('lifetime_rss_peak_kib')
        rows.append(row)
    inventory.append(dict(suite=plan['suite'],registered=len(plan['rows']),recorded=good,failed=fail,missing=missing,sha256=registered))
group=defaultdict(dict)
keys='suite work workers pass_name keys payload shards pipeline io_threads durability seconds warmup rate'.split()
for r in rows:
    group[tuple(r[k] for k in keys)][(r['rep'],r['engine'])]=r
for k,g in group.items():
    for pair in [('nazo','kevy'),('redis','valkey')]:
        if not any(e==pair[0] for _,e in g) or not any(e==pair[1] for _,e in g):continue
        base=dict(zip(keys,k));base.update(numerator=pair[0],denominator=pair[1])
        for metric in ['throughput','cpu_ns_per_op','rss_kib','pss_kib','p95_ns','p99_ns','p999_ns','read_p95_ns','write_p95_ns','read_p99_ns','write_p99_ns','read_p999_ns','write_p999_ns','deadline_fraction','drain_ns']:
            values=[]
            for rep in range(5):
                x,y=(g.get((rep,arm),{}) for arm in pair)
                values.append(x[metric]/y[metric] if x.get('status')==y.get('status')=='recorded' and x.get(metric) is not None and y.get(metric) not in (None,0) else None)
            if not any(v is not None for v in values):continue
            row=base|dict(metric=metric,paired_count=sum(v is not None for v in values),**{f'rep{i}':v for i,v in enumerate(values)})
            if all(v is not None for v in values):
                m=statistics.median(values);row['median']=m
                limit=(m<.95 if metric=='throughput' else m>1.05 if metric in ['cpu_ns_per_op','rss_kib','pss_kib'] else m>1.10 if metric.endswith('_ns') and metric!='drain_ns' else None)
                row['review']=limit
            pairs.append(row)
def csvfile(path,records):
    if not records:return
    keys=list(dict.fromkeys(k for row in records for k in row))
    with (a.out/path).open('w') as f:
        w=csv.DictWriter(f,keys);w.writeheader();w.writerows(records)
csvfile('stock-processes.csv',rows);csvfile('stock-paired.csv',pairs)
(a.out/'inventory.json').write_text(json.dumps(inventory,indent=2)+'\n')
print(inventory)
