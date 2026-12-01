"""Rebuild U native workload, resource and quantile comparisons from raw process receipts."""
import argparse
import csv
import gzip
import hashlib
import json
import math
from collections import Counter, defaultdict
from pathlib import Path
from statistics import median

def sha(value):
    return hashlib.sha256(value).hexdigest()

def check(ok, message):
    if not ok:
        raise ValueError(message)

def quantiles(buckets, expected, summary=None):
    counts = {}
    prev = -1
    for value, n in buckets:
        check(isinstance(n, int) and n > 0 and value > prev, 'invalid histogram')
        counts[value] = n
        prev = value
    check(sum(counts.values()) == expected, 'histogram population')
    output = {}
    for field, fraction in [('p95_ns', .95), ('p99_ns', .99), ('p999_ns', .999)]:
        quantile = None
        if expected:
            rank = math.ceil(fraction * expected)
            cumulative = 0
            for value, n in counts.items():
                cumulative += n
                if cumulative >= rank:
                    quantile = value
                    break
        if summary and field == 'p999_ns' and 'p999_raw_ns' in summary:
            check(summary['p999_raw_ns'] == quantile, 'raw P99.9')
        if field == 'p999_ns' and expected < 100_000:
            quantile = None
        if summary:
            check(summary[field] == quantile, f'{field}: {summary[field]} vs {quantile}')
        if quantile is not None:
            output[field] = quantile
    return Counter(counts), output

def regular(row, raw, receipt):
    m = raw['result']['measurement']
    warm = raw['result']['warmup']
    config = raw['config']
    arm = {'candidate':'nazo','af3':'nazo'}.get(row['arm'], row['arm'])
    expected_config = dict(engine=arm, keys=row['keys'], payload=row['payload'], pass_name=row['pass'],
                           seed=row['seed'], workload=row['work'], threads=row['threads'], mode='memory',
                           shards=256, pipeline=1)
    for field, value in expected_config.items():
        check(config['pass' if field == 'pass_name' else field] == value, 'configuration ' + field)
    args = receipt['argv']
    check(args[:3] == ['taskset','-c','0,1,2,3,4'], 'affinity')
    check(receipt['env'] == {'AUDIT_CPUS':'0,1,2,3', 'AUDIT_STEPS': str(row['steps'])}, 'env')
    n = row['threads'] * row['steps']
    kinds = ['read_operations','write_operations','churn_pairs','transactions']
    for phase, steps in [(m, row['steps']), (warm,256000)]:
        check(phase['errors']==0 and phase['operations']==steps*row['threads'], 'phase work/errors')
        check(sorted(w['worker_id'] for w in phase['workers']) == list(range(row['threads'])), 'worker ids')
        check(all(w['operations']==steps for w in phase['workers']), 'per-worker work')
        check(sum(phase[k] for k in kinds)==phase['operations'], 'unit classification')
        for k in kinds:
            check(sum(w[k] for w in phase['workers'])==phase[k], 'per-worker classification')
    if row['arm'] != 'generator':
        oracle = raw['result']['oracle']
        check(oracle['passed'] and oracle['verified_keys'] == row['keys'], 'oracle')
    check(m['server_before'] is None and m['server_after'] is None, 'unexpected remote process')
    phase_cpu = m['process_cpu_after_ns'] - m['process_cpu_before_ns']
    wall = m['process_cpu_wall_window_ns']
    check(phase_cpu==m['client_cpu_ns'] and 0<phase_cpu<=5*wall*1.01, 'phase clock')
    life_cpu=(receipt['child_cpu_user_s']+receipt['child_cpu_system_s'])*1e9
    check(life_cpu + 1e4 >= phase_cpu, 'phase vs lifetime CPU')
    out={'ops_s':n*1e9/wall, 'cpu_ns_op':phase_cpu/n, 'peak_rss_kib':m['total_sampled_peak']['rss_kib'],
         'peak_pss_kib':m['total_sampled_peak']['pss_kib'], 'lifetime_cpu_ns_per_measured_op':life_cpu/n,
         'lifetime_rss_kib':receipt['child_max_rss_kib']}
    counts = {}
    role_samples = {}
    for field, role, count in [('latency','aggregate',n),('read_latency','read',m['read_operations']),
                               ('write_latency','write',n-m['read_operations'])]:
        population = count if row['pass']=='latency' else 0
        role_samples[role]=population
        h=m[field]
        check(h['samples']==population, 'role denominator')
        counts[role], qs=quantiles(m[field+'_hdr']['recorded_buckets'], population, h)
        for k,v in qs.items():
            out[role+'_'+k]=v
    check(counts['aggregate'] == counts['read'] + counts['write'], 'role bucket sum')
    return out, role_samples, tuple(m[k] for k in kinds), n

def extra(row, raw, receipt):
    check(receipt['argv'][:3]==['taskset','-c','0'] and receipt['argv'][4:]==row['argv'], 'extra argv')
    check(raw['oracle'] is True, 'extra oracle')
    life_cpu=(receipt['child_cpu_user_s']+receipt['child_cpu_system_s'])*1e9
    wall=raw['wall_ns']
    cpu=raw['process_cpu_ns']
    # Very short sweeps bracket different clocks in different order.
    check(wall>0 and 0<cpu<=life_cpu+1e4, 'extra clocks')
    out=dict(lifetime_rss_kib=receipt['child_max_rss_kib'],after_rss_kib=raw['after']['rss_kib'],
             after_pss_kib=raw['after']['pss_kib'])
    if row['observer']=='first-sweep':
        check(raw['observations']==1 and raw['records']==131072 and raw['second_examined']==0, 'sweep')
        check(raw['removed']==(131072 if row['case']=='batch' else 0), 'sweep removed')
        for field in ['wall_ns','process_cpu_ns','examined','removed','second_wall_ns','second_process_cpu_ns']:
            out[field]=raw[field]
        out['post_drop_pss_kib']=raw['post_drop']['pss_kib']
        return out, {}, (raw['removed'],), 1
    n=102400
    check(raw['operations']==n and raw['seed']==row['rep'], 'extra work/seed')
    width=8 if row['case']=='8dup' else int(row['case'])
    u=2 if row['case']=='8dup' else width
    check((raw['positions'],raw['distinct'])==(width,u), 'extra width')
    oracle=sum((g*u + i%u)%5!=3 for g in range(32) for i in range(width))*3200
    check(raw['checksum']==oracle, 'fixture checksum')
    population=n if row['observer']=='latency' else 0
    check(raw['samples']==population, 'extra population')
    counts,qs=quantiles(sorted((int(k),v) for k,v in raw['integer_ns_counts'].items()),population,raw)
    out.update(ops_s=n*1e9/wall,cpu_ns_op=cpu/n,lifetime_cpu_ns_per_measured_op=life_cpu/n)
    out.update({'aggregate_'+k:v for k,v in qs.items()})
    return out, {'aggregate':population}, (oracle,), n

def save_table(path, rows):
    if not rows:
        path.write_text('')
        return
    with path.open('w') as f:
        writer = csv.DictWriter(f,fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument('source',type=Path)
    ap.add_argument('output',type=Path)
    ap.add_argument('--elf-dir',type=Path)
    args=ap.parse_args()
    src=args.source
    out=args.output
    out.mkdir(parents=True,exist_ok=True)
    ident=json.loads((src/'identity.json').read_bytes())
    summary={'files':{}, 'elf_checks':{}, 'panels':{}, 'failed':[], 'incomplete_attempts':[],
             'comparison_mismatches':[], 'U_pair_tables':{}}
    if args.elf_dir:
        for name,record in ident['binaries'].items():
            actual=sha((args.elf_dir/name).read_bytes())
            check(actual==record['sha256'],'executable identity '+name)
            summary['elf_checks'][name]=actual
    all_pairs=[]
    process_rows=[]
    for panel,plan_file,raw_dir,extract,comparisons in [
        ('ordinary','plan.json','raw',regular,[('candidate','af3'),('candidate','kevy')]),
        ('extra','extra-plan.json','extra-raw',extra,[('candidate-dynamic','af3-static'),
         ('candidate-static','af3-static'),('candidate-dynamic','candidate-static'),('candidate','af3')])]:
        data=(src/plan_file).read_bytes()
        summary['files'][plan_file]=sha(data)
        rows=json.loads(data)['rows']
        ids={r['id'] for r in rows}
        check(len(ids)==len(rows),'plan repeats')
        dirname=src/raw_dir
        completed={f.name.removesuffix('.receipt.json') for f in dirname.glob('*.receipt.json')}
        started={f.stem for f in dirname.glob('*.started')}
        check(completed<=started<=ids, 'unplanned or missing started id')
        summary['incomplete_attempts']+=sorted(started-completed)
        groups=defaultdict(dict)
        hashes=[]
        for row in rows:
            tag=row['id']
            if tag not in completed:continue
            try:
                b=(dirname/(tag+'.receipt.json')).read_bytes()
                rec=json.loads(b)
                start=(dirname/(tag+'.started')).read_bytes()
                zipped=(dirname/(tag+'.json.gz')).read_bytes()
                raw=gzip.decompress(zipped)
                hashes.append([tag,sha(b),sha(zipped),sha(start)])
                check(sha(raw)==rec['stdout_sha256'],'stdout digest')
                check(rec['exit']==0,'exit '+str(rec['exit']))
                name='af3' if row['arm'].startswith('af3') else 'candidate'
                if panel=='extra':name='extra-'+name
                check(rec.get('elf_sha256',rec.get('sha256'))==ident['binaries'][name]['sha256'],'ELF')
                metrics,roles,counts,n=extract(row,json.loads(raw),rec)
                observe=row.get('pass',row.get('observer'))
                group=groups[row['case'],observe]
                group[row['rep'],row['arm']]=(metrics,roles,counts)
                process_rows.append(dict(panel=panel,id=tag,operations=n,roles=json.dumps(roles,separators=(',',':')),
                                         counts=json.dumps(counts),metrics=json.dumps(metrics,separators=(',',':'))))
            except Exception as e:
                summary['failed'].append(dict(tag=tag,problem=str(e)))
        total=sum(len(g) for g in groups.values())
        summary['panels'][panel]=dict(planned=len(rows),started=len(started),completed=len(completed),valid=total,
                                     digest_order='plan order, tag and SHA-256 of raw receipt / compressed stdout / started marker',
                                     evidence_digest=sha(json.dumps(hashes,separators=(',',':')).encode()))
        for (case,obs),group in sorted(groups.items()):
            for candidate,ref in comparisons:
                metrics=defaultdict(dict)
                for r in range(5):
                    a=group.get((r,candidate)); b=group.get((r,ref))
                    if a is None or b is None:continue
                    check(a[1:]==b[1:],'unmatched actual work/population '+case)
                    for k in a[0].keys()&b[0].keys():
                        if b[0][k]>0:metrics[k][r]=a[0][k]/b[0][k]
                for k,pairs in sorted(metrics.items()):
                    tail=k.startswith(('aggregate_','read_','write_'))
                    direction='low' if k=='ops_s' else 'high'
                    bound=.95 if k=='ops_s' else (1.10 if tail else (1.05 if k in ['cpu_ns_op','peak_rss_kib','peak_pss_kib'] else None))
                    bad=lambda v:v<1 if direction=='low' else v>1
                    through_bound=lambda v: bound is not None and (v<bound if direction=='low' else v>bound)
                    m=median(pairs.values()) if len(pairs)==5 else None
                    all_pairs.append(dict(panel=panel,case=case,observer=obs,candidate=candidate,reference=ref,
                         metric=k,pairs=len(pairs),median=m,review=through_bound(m) if m is not None and bound else None,
                         worse_reps=','.join(str(r+1) for r,v in pairs.items() if bad(v)),
                         threshold_cross_reps=','.join(str(r+1) for r,v in pairs.items() if through_bound(v)),
                         **{f'r{r+1}':pairs.get(r) for r in range(5)}))
    index={(r['panel'],r['case'],r['observer'],r['candidate'],r['reference'],r['metric']):r for r in all_pairs}
    for panel,fname in [('ordinary','native-pairs.csv'),('extra','extra-pairs.csv')]:
        f=src/fname
        if not f.exists():continue
        table_bytes=f.read_bytes()
        rows=list(csv.DictReader(table_bytes.decode().splitlines()))
        counts=Counter()
        for ur in rows:
            key=(panel,ur['case'],ur['observer'],ur['candidate'],ur['reference'],ur['metric'])
            vr=index.get(key)
            counts['lines']+=1
            if not vr:
                summary['comparison_mismatches'].append(dict(cell=key,reason='missing qualified pair'))
                continue
            # U can still be writing new rows. Compare only immutable repetitions it reported.
            for fld in ['r1','r2','r3','r4','r5','median']:
                if ur.get(fld):
                    counts['numbers']+=1
                    if vr[fld] is None or not math.isclose(vr[fld],float(ur[fld]),rel_tol=1e-10,abs_tol=1e-12):
                        summary['comparison_mismatches'].append(dict(cell=key,field=fld,V=vr[fld],U=ur[fld]))
            if ur.get('warning') and str(vr['review'])!=ur['warning']:
                summary['comparison_mismatches'].append(dict(cell=key,reason='threshold mismatch'))
        summary['U_pair_tables'][fname]=dict(counts,sha256=sha(table_bytes))
    save_table(out/'pairs.csv',all_pairs)
    save_table(out/'processes.csv',process_rows)
    summary['five_pair_metric_rows']=sum(x['pairs']==5 for x in all_pairs)
    summary['five_pair_threshold_review_rows']=sum(x['review'] is True for x in all_pairs)
    (out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n')
    print(json.dumps({k:summary[k] for k in ['panels','failed','five_pair_metric_rows','five_pair_threshold_review_rows','comparison_mismatches']}))
if __name__=='__main__':
    main()
