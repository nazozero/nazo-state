"""Read frozen U plans and completed attempts. Never start, rerun, or modify a measurement."""
import argparse
from collections import Counter, defaultdict
import csv
import gzip
import hashlib
import importlib.util
import json
import math
from pathlib import Path
import statistics

def sha(b):
    return hashlib.sha256(b).hexdigest()

def checked_metric(x, actual):
    if not math.isclose(x,actual,rel_tol=1e-9,abs_tol=1e-6):
        raise ValueError(f'{x} differs from {actual}')

def push_tail(out, tag, h):
    if h is None or h['samples']==0:
        return
    for q in ('p95','p99','p999'):
        value=h[q+'_ns']
        if q=='p999' and h['samples']<100000:
            if value is not None:
                raise ValueError('uncounted P99.9')
        elif value is not None:
            out[tag+q]=value

def inspect_runtime_receipt(row, rec, raw, plan, area):
    attempt=json.loads((area/'attempt.json').read_bytes())
    if (attempt['id'],attempt['plan_sha256'])!=(row['id'],rec['plan_sha256']):
        raise ValueError('attempt identity')
    if rec['exit_code']!=0 or rec.get('timeout') or not rec['pid']:
        raise ValueError('status disagrees with exit / timeout')
    if any(z['status'] not in ('not_started','group_already_exited','no_live_members')
           for z in rec['cleanup'].values()):
        raise ValueError('unexpected cleanup outcome')
    mask=','.join(map(str,plan['cpus']))
    if len(set(plan['cpus']))!=5 or row['argv'][:3]!=['taskset','-c',mask]:
        raise ValueError('process CPU budget')
    if row['pass_name']=='observer':
        if rec['argv']!=row['argv']:raise ValueError('observer argv')
        return
    engine=row['engine']
    opened=row['pass_name']=='open'
    if engine not in ('redis','valkey'):
        if rec['argv']!=row['argv']:raise ValueError('native argv')
        return
    if opened:
        info=rec['server_info']
        cfg=rec['server_config']
        active=rec['server_argv']
        if active[:4]!=['taskset','-c',mask,plan['servers'][engine]['path']]:
            raise ValueError('open server executable or CPU budget')
    else:
        cfg=raw[0]['result']['effective_configuration']
        info=cfg['server_info']
        if rec['argv']!=row['argv']:raise ValueError('closed server argv')
    server_info=dict(x.split(':',1) for x in info.splitlines() if ':' in x)
    fixed=plan['servers'][engine]
    expected=fixed['expected_source']
    if (server_info[engine+'_version']!=expected['version'] or
        not expected['commit'].startswith(server_info['redis_git_sha1']) or
        len(server_info['redis_git_sha1'])<7 or server_info['redis_git_dirty']!='0'):
        raise ValueError('effective server build identity')
    required={'maxmemory':'0','maxmemory-policy':'noeviction','io-threads':str(row['io_threads']),
             'appendonly':'yes' if row['durability']=='durable' else 'no'}
    if not opened:
        required.update({'appendfsync':'always','no-appendfsync-on-rewrite':'no','auto-aof-rewrite-percentage':'0'})
    if any(cfg.get(k)!=v for k,v in required.items()):
        raise ValueError('effective server configuration')
    if opened:
        pid=server_info['process_id'];port=server_info['tcp_port']
        argv=[arg.replace('{server_pid}',pid).replace('{port}',port) for arg in row['argv']]
        if rec['argv']!=argv:raise ValueError('open client/server argv binding')

def evaluate(row, data, cpu_count, stock):
    v=stock.check_output(row,data,cpu_count)
    if v.get('errors'):raise ValueError('; '.join(v['errors']))
    result={}
    if row['pass_name']=='observer':
        return result, {x['engine']+'/'+x['mode']:x['samples'] for x in data}, v.get('blockers', [])
    out=data[0];pops={}
    if row['pass_name']=='open':
        m=out['metrics']
        n=m['completed']
        assert n==m['reads']+m['writes'] and m['offered']==n
        for group in (out['workers'], out['windows']):
            for key in ('offered','completed','reads','writes','errors','completed_within_measurement_deadline','late_starts'):
                if sum(x['metrics'][key] for x in group)!=m[key]:
                    raise ValueError('open worker or window disagree with aggregate '+key)
            for x in group:
                item=x['metrics']
                if item['offered']!=item['completed'] or not 0<=item['completed_within_measurement_deadline']<=item['completed']:
                    raise ValueError('open subgroup denominator or deadline')
            for role in ('read_latency','write_latency'):
                for stage in ('arrival_to_start','start_to_finish','arrival_to_finish'):
                    buckets=[(x['metrics'][role][stage] or {}).get('recorded_buckets',[]) for x in group]
                    if stock.combine(buckets)!=(m[role][stage] or {}).get('recorded_buckets',[]):
                        raise ValueError('open worker or window role histogram '+role+' '+stage)
        duration_ns=round(row['seconds']*1e9)
        result['throughput']=n*1e9/(duration_ns+out['all_work_drain_ns'])
        checked_metric(result['throughput'],out['completed_ops_per_second_including_background_drain'])
        checked_metric(n*1e9/(duration_ns+out['request_drain_ns']),out['completed_ops_per_second_including_drain'])
        for resource in ('rss','pss'):
            # Endpoints only. Do not present the larger of two snapshots as a continuous peak.
            for where in ('before','after'):
                client=out['memory_'+where][resource+'_kib']
                server=out['server_memory_'+where] or {}
                result[resource+'_at_'+where]=client+server.get(resource+'_kib',0)
        if out['warmup_backlog_ns']==0 and out['cpu_snapshot_late_ns']<=1000000:
            result['cpu']=(out['process']['cpu_ns']+(out['server_cpu_ns'] or 0))/n
            checked_metric(result['cpu'],out['total_cpu_ns_per_completed'])
        result['cutoff_fraction']=m['completed_within_measurement_deadline']/n
        result['drain_ns']=out['all_work_drain_ns']
        for role,h in [('all',m['arrival_to_finish']),('read',m['read_latency']['arrival_to_finish']),('write',m['write_latency']['arrival_to_finish'])]:
            push_tail(result,role+'_',h)
            pops[role]=0 if h is None else h['samples']
    else:
        m=out['result']['measurement'];n=m['operations']
        if n!=sum(w['operations'] for w in m['workers']):raise ValueError('sum of worker operations')
        for key in ('read_operations','write_operations','churn_pairs','transactions'):
            if m[key]!=sum(w[key] for w in m['workers']):
                raise ValueError('closed worker role totals '+key)
        if m['errors'] or not out['result']['oracle']['passed']:raise ValueError('oracle or API errors')
        result['throughput']=n/m['elapsed_seconds']
        result['cpu']=(m['client_cpu_ns']+(m['server_cpu_ns'] or 0))/n
        checked_metric(result['cpu'],m['total_cpu_ns_per_operation'])
        checked_metric(result['throughput'],m['operations_per_second'])
        result['rss']=m['total_sampled_peak']['rss_kib']
        result['pss']=m['total_sampled_peak']['pss_kib']
        for role,key in [('all','latency'),('read','read_latency'),('write','write_latency')]:
            push_tail(result,role+'_',m[key]);pops[role]=m[key]['samples']
    return result,pops,v.get('blockers', [])

p=argparse.ArgumentParser(description=__doc__)
p.add_argument('--frozen-root',type=Path,required=True)
p.add_argument('--plan-dir',type=Path,required=True)
p.add_argument('--output-dir',type=Path,required=True)
p.add_argument('--runs-root',type=Path,help='Optional path containing PLAN_NAME/runs/ID; otherwise use each frozen directory')
args=p.parse_args()
spec=importlib.util.spec_from_file_location('frozen_verifier',args.frozen_root/'acceptance/verify.py')
stock=importlib.util.module_from_spec(spec);spec.loader.exec_module(stock)
dims=['suite','work','workers','pass_name','keys','payload','shards','pipeline','io_threads','durability','seconds','warmup','rate']
coverage={};windows=[];groups=defaultdict(dict);all_pairs=[];exceptions=[];fingerprints=[];popcounts=Counter();qualifications=[]
for path in sorted(args.plan_dir.glob('*.json.gz')):
    plan_bytes=gzip.decompress(path.read_bytes());plan=json.loads(plan_bytes)
    intended=sha(plan_bytes)
    rows=plan['rows'];ids=[r['id'] for r in rows]
    assert len(ids)==len(set(ids)) and plan['criteria']==json.loads((args.frozen_root/'acceptance/criteria.json').read_bytes())
    suite=rows[0]['suite']
    plan_name=path.name.removesuffix('.json.gz')
    counts=Counter(planned=len(rows))
    selected=plan_name!='durable'
    if plan['build']['git_head']!='ce9613752e4dcde5eaca050302e612e53300a7e2' or plan['build']['git_status']:
        raise ValueError('wrong or dirty candidate '+plan_name)
    for row in rows:
        area=(args.runs_root/plan_name/'runs'/row['id']) if args.runs_root else Path(row['directory'])
        rec=area/'receipt.json'
        if not rec.exists():
            counts['started_without_receipt' if (area/'attempt.json').exists() else 'unstarted']+=1
            continue
        try:
            rawrec=rec.read_bytes();r=json.loads(rawrec)
            counts['receipts']+=1
            assert r['plan_sha256']==intended and r['row']==row and r['id']==row['id']
            if not selected:
                raise ValueError('receipt appeared under the superseded durable plan')
            for file,digest in r['artifacts'].items():
                if sha((area/file).read_bytes())!=digest:raise ValueError('artifact digest '+file)
            if r['status']!='recorded':
                counts['failed']+=1;exceptions.append([row['id'],r.get('failure',r['status'])]);continue
            data=[json.loads(line) for line in (area/'stdout.jsonl').read_bytes().splitlines() if line.strip()]
            inspect_runtime_receipt(row,r,data,plan,area)
            vals,pops,notes=evaluate(row,data,len(plan['cpus']),stock)
            for role,n in pops.items():
                qualifications.append([plan_name,row['id'],role,n,n>=100000,' | '.join(notes)])
            if row['pass_name']=='open':
                for window in sorted(data[0]['windows'],key=lambda v:v['scheduled_window']):
                    metrics=window['metrics']
                    for role,value in [('all',metrics['arrival_to_finish']),('read',metrics['read_latency']['arrival_to_finish']),('write',metrics['write_latency']['arrival_to_finish'])]:
                        value=value or {}
                        samples=value.get('samples',0)
                        windows.append([row['id'],window['scheduled_window'],role,samples,samples>=100000,value.get('p95_ns'),value.get('p99_ns'),value.get('p999_ns')])
            counts['verified']+=1
            fingerprints.append([plan_name,row['id'],sha(rawrec),r['artifacts'].get('stdout.jsonl')])
            for role,n in pops.items():
                if not n:continue
                popcounts[suite+'/'+role+('/p999_count_ok' if n>=100000 else '/below_100k')]+=1
            groups[((plan_name,)+tuple(row[k] for k in dims),row['rep'],row['seed'])][row['engine']]=vals
        except (KeyError,ValueError,FileNotFoundError,AssertionError) as e:
            counts['invalid']+=1;exceptions.append([row['id'],type(e).__name__+' '+str(e)])
    coverage[plan_name]={'suite':suite,'in_formal_denominator':selected,'plan_sha256':intended,'counts':dict(counts)}
summaries=defaultdict(list)
for (cell,rep,seed),arms in groups.items():
    for numerator,ref in [('nazo','kevy'),('redis','valkey')]:
        if numerator not in arms or ref not in arms:continue
        for metric,x in arms[numerator].items():
            y=arms[ref].get(metric)
            if y is None or not y:continue
            ratio=x/y
            reg=(metric=='throughput' and ratio<.95 or (metric in ('cpu','rss','pss') or metric.startswith(('rss_at_','pss_at_'))) and ratio>1.05 or metric.endswith(('p95','p99','p999')) and ratio>1.10)
            all_pairs.append([*cell,numerator,ref,rep,seed,metric,ratio,reg])
            summaries[(cell,numerator,ref,metric)].append((rep,ratio,reg))
root=args.output_dir;root.mkdir(parents=True,exist_ok=True)
def write_csv(name,header,rows):
    with (root/name).open('w') as f:
        w=csv.writer(f,lineterminator='\n');w.writerow(header);w.writerows(rows)
write_csv('pairs.csv',['plan']+dims+['numerator','denominator','rep','seed','metric','ratio','crossed_review_line'],all_pairs)
write_csv('role-qualification.csv',['plan','id','population','sample_count','meets_count_for_p999','frozen_verifier_notes'],qualifications)
write_csv('input-hashes.csv',['plan','id','receipt_sha256','stdout_sha256'],fingerprints)
write_csv('open-window-qualification.csv',['id','scheduled_window','population','samples','meets_count_for_p999','p95_ns','p99_ns','p999_ns'],windows)
formal=[];partial=0
for (cell,numerator,ref,metric),obs in sorted(summaries.items()):
    if len({r[0] for r in obs})<5:partial+=1;continue
    ordered=sorted(obs)
    formal.append([*cell,numerator,ref,metric,len(obs),statistics.median(r[1] for r in obs),min(r[1] for r in obs),max(r[1] for r in obs),sum(r[2] for r in obs)])
write_csv('five-pair-metrics.csv',['plan']+dims+['numerator','denominator','metric','pairs','median','min','max','adverse_repeats_over_review_line'],formal)
active=[m for m in coverage.values() if m['in_formal_denominator']]
counts_total={k:sum(rec['counts'].get(k,0) for rec in active) for k in ('planned','receipts','verified','failed','invalid','started_without_receipt','unstarted')}
assert counts_total['planned']==1274
out={'coverage':coverage,'formal_counts':counts_total,'superseded_durable_plan':'160 planned, excluded; original path. durable-volume is the registered active ext4 campaign.',
'raw_receipts_hashed':len(fingerprints),'partial_metric_comparisons':partial,'five_pair_metrics':len(formal),
     'role_sample_count_qualification_rows':dict(popcounts),'exceptions':exceptions,
     'semantic_scope':'Only stock Nazo/Kevy are same deployment embedded calls. Redis/Valkey stock rows use TCP, and neither timing pass nor transport can be substituted for frozen network comparisons. Observer is separate.'}
(root/'summary.json').write_text(json.dumps(out,indent=2)+'\n')
