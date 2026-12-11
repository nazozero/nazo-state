#!/usr/bin/env python3
"""Read archived benchmark receipts; no product execution or import of prior analyzers."""
import argparse
import collections
import hashlib
import json
import math
from pathlib import Path
import statistics
import zipfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--archives', required=True, type=Path, help='Directory containing the three original ZIP archives')
parser.add_argument('--output', required=True, type=Path, help='JSON report output path; parent directory must exist')
args = parser.parse_args()
ROOT = args.archives
OUTPUT = args.output
VARIANTS = {
    'tracking-isolated': '3dafb7232df15fd6fc37d2daa14c5c70e7442ffb438003cee44c05a632c5ac49',
    'tracking-two-reactor-smt': '0d443cd0d7a3090dcce6ce964cff452b9d593951c2e1f5b0404ecef13a52e9bf',
    'array-isolated': '899b78b505797a533c26a3190accb8e94a1580080730176de315759d9fb6d9a2',
}
METRICS = ['commands_per_second','cpu_ns','p99_us','client_cpu_ns_per_command',
    'total_cpu_ns_per_command','rss_kib','pss_kib','client_rss_kib','client_pss_kib',
    'total_rss_kib','total_pss_kib']
checks = 0
errors = []
report = {'scope':'ZIP bytes, raw measured rows, histograms, CPU boundaries, threads, smaps, all AA/AB medians; no benchmark rerun', 'studies':{}}

def check(ok, context):
    global checks
    checks += 1
    if not ok:
        errors.append(context)

def eq(a,b,context):
    check(math.isclose(a,b,rel_tol=1e-10,abs_tol=1e-10),context)

def smaps(sample,ctx):
    raw = {}
    for line in sample['smaps_rollup_raw'].splitlines():
        p = line.split()
        if len(p)==3 and p[0].endswith(':') and p[2]=='kB':
            raw[p[0][:-1]] = int(p[1])
    check(raw == sample['smaps_rollup_kib'],ctx+' raw smaps')
    check(raw['Pss'] == sample['pss_kib'],ctx+' Pss')
    return raw

def quantile(hist, percent):
    target = math.ceil(sum(hist.values())*percent/100)
    cumulative = 0
    for upper,count in sorted(hist.items()):
        cumulative += count
        if cumulative >= target:
            return upper/1000
    raise ValueError('empty histogram')

def stat(t):
    raw=t['stat_raw']; left=raw.index('('); right=raw.rindex(')'); fields=raw[right+1:].split()
    return {'tid':int(raw[:left]),'comm':raw[left+1:right],'state':fields[0],
        'utime_ticks':int(fields[11]),'stime_ticks':int(fields[12]),'starttime_ticks':int(fields[19])}

for variant, expected_sha in VARIANTS.items():
    path=ROOT/f'session-c-repeat-{variant}-48774323348-1.zip'
    actual_sha=hashlib.sha256(path.read_bytes()).hexdigest()
    check(actual_sha==expected_sha,variant+' archive hash')
    record={'zip_sha256':actual_sha,'measured_rows':0,'all_final_states':True,'durable_reopen':0,
        'time_cap_rows':[],'low_sample_rows':[],'cases':[], 'thread_activity':[], 'memory_modes':{}}
    with zipfile.ZipFile(path) as z:
        obj=lambda n:json.loads(z.read(n))
        declaration=obj('declaration.json'); result=obj('result.json')
        record['result_status']=result['status']; record['resources']=declaration['resources']
        record['result_failure']=result.get('failure'); record['independent_failures']=result.get('independent_failures')
        hist_roots=collections.defaultdict(dict)
        for n in z.namelist():
            if '/hist/' in n and n.rsplit('/',1)[1].isdigit():
                p=n.split('/'); hist_roots[p[3]][int(p[-1])]=n
        combined_cases={}
        for panel in ('all-cases-aa','all-cases-ab'):
            rows=[json.loads(x) for x in z.read('runs/'+panel+'/runs.jsonl').splitlines()]
            summary=obj('runs/'+panel+'/paired-summary.json')
            expected_cases={c['label']:c for c in summary['cases']}
            record['measured_rows'] += len(rows)
            check(len(rows)==84,variant+' '+panel+' count')
            paired=collections.defaultdict(dict)
            memory=collections.defaultdict(list)
            for row in rows:
                ctx=f"{variant}/{panel}/{row['ordinal']}"
                check(row['final_state_verified'],ctx+' final state');record['all_final_states'] &=row['final_state_verified']
                if row['mode']!='memory':
                    check(row['reopen_verified'],ctx+' reopen');record['durable_reopen']+=bool(row['reopen_verified'])
                check(row['commands']==sum(s['commands'] for s in row['samples']),ctx+' command sum')
                check(row['batches']==sum(s['batches'] for s in row['samples']),ctx+' batch sum')
                check(row['commands']==row['batches']*row['pipeline'],ctx+' command denominator')
                eq(row['commands_per_second'],row['commands']/row['seconds'],ctx+' throughput')
                boundaries=row['server_boundary_samples'];cpu=boundaries['after']['cpu_ns']-boundaries['before']['cpu_ns']
                eq(cpu,boundaries['server_cpu_ns'],ctx+' server delta')
                eq(row['cpu_ns'],cpu/row['commands'],ctx+' server per op')
                wall=(boundaries['wall_end_monotonic_ns']-boundaries['wall_start_monotonic_ns'])/1e9
                eq(wall,boundaries['wall_seconds'],ctx+' wall')
                if row['clients']==4: eq(row['seconds'],wall,ctx+' coordinator wall')
                else: eq(row['seconds'],row['samples'][0]['seconds'],ctx+' driver wall')
                client_cpu=0
                for client in row['client_boundary_samples']:
                    delta=client['after']['cpu_ns']-client['before']['cpu_ns'];client_cpu+=delta
                    eq(delta,client['cpu_ns'],ctx+' client delta')
                    for endpoint in ('before','after'):smaps(client[endpoint],ctx+' client '+endpoint)
                eq(client_cpu/row['commands'],row['client_cpu_ns_per_command'],ctx+' client per op')
                eq((client_cpu+cpu)/row['commands'],row['total_cpu_ns_per_command'],ctx+' total per op')
                for endpoint in ('before','after'):smaps(boundaries[endpoint],ctx+' server '+endpoint)
                for field in ('rss_kib','pss_kib'):
                    check(row[field]==boundaries['after'][field],ctx+' '+field)
                    check(row['client_'+field]==sum(c['after'][field] for c in row['client_boundary_samples']),ctx+' client '+field)
                    check(row['total_'+field]==row[field]+row['client_'+field],ctx+' total '+field)
                badtime=[i for i,s in enumerate(row['samples']) if s['seconds']<5]
                badsample=[i for i,s in enumerate(row['samples']) if s['batches']<1000]
                if badtime: record['time_cap_rows'].append({'panel':panel,'ordinal':row['ordinal'],'label':row['case']['label'],'role':row['role'],'bad_clients':badtime,'seconds':[s['seconds'] for s in row['samples']],'batches':[s['batches'] for s in row['samples']],'cap':row['batch_cap_per_client'],'wal_bytes':row['wal_file_bytes']})
                if badsample: record['low_sample_rows'].append(ctx)
                check(row['time_target_met']==(not badtime),ctx+' time gate')
                check(row['minimum_batches_met']==(not badsample),ctx+' batch gate')
                pooled=collections.Counter(); key=row['raw_evidence'].rstrip('/').split('/')[-1]
                for i,s in enumerate(row['samples']):
                    hist=collections.Counter()
                    for line in z.read(hist_roots[key][i]).splitlines():
                        upper,n=map(int,line.split());check(n>0 and upper>=0,ctx+' histogram bin');hist[upper]+=n
                    check(sum(hist.values())==s['batches'],ctx+' histogram count')
                    for p in (50,99):eq(quantile(hist,p),s['p'+str(p)+'_us'],ctx+' client quantile')
                    pooled.update(hist)
                check(sum(pooled.values())==row['batches'],ctx+' pooled hist count')
                for p in (50,99):eq(quantile(pooled,p),row['p'+str(p)+'_us'],ctx+' pooled quantile')
                obs=row['server_thread_observations'];before=obs['before'];after=obs['after']
                check(before['finished_monotonic_ns']<=boundaries['wall_start_monotonic_ns'] and after['started_monotonic_ns']>=boundaries['wall_end_monotonic_ns'],ctx+' thread outside window')
                previous={t['tid']:t for t in before['threads']};active=[]
                for snap in (before,after):
                    for t in snap['threads']:check(stat(t)==t['stat'],ctx+' raw stat')
                for t in after['threads']:
                    if not t['comm'].startswith('nazo-io-'):continue
                    old=previous[t['tid']];a=stat(old);b=stat(t)
                    check(a['starttime_ticks']==b['starttime_ticks'],ctx+' starttime')
                    ticks=b['utime_ticks']+b['stime_ticks']-a['utime_ticks']-a['stime_ticks']
                    active.append({'name':t['comm'],'affinity':t['affinity'],'ticks':ticks,'seconds':ticks/after['clock_ticks_per_second']})
                expected=2 if variant=='tracking-two-reactor-smt' and row['effective_mode']!='write-group' else 0
                check(len(active)==expected,ctx+' expected reactors')
                if active:check(sorted(t['affinity'][0] for t in active)==declaration['resources']['server_cpus'] and all(len(t['affinity'])==1 for t in active),ctx+' reactor affinity')
                record['thread_activity'].append({'panel':panel,'label':row['case']['label'],'role':row['role'],'workers':active})
                memory[(row['case']['label'],row['role'])].append({k:boundaries['after']['smaps_rollup_kib'].get(k) for k in ('Pss','Pss_Anon','Pss_File','AnonHugePages','Private_Clean','Private_Dirty')})
                paired[(row['case']['label'],row['pair'])][row['role']]=row
            roles=('baseline_a','baseline_b') if panel.endswith('aa') else ('baseline','candidate')
            for label in expected_cases:
                pairs=[]
                for p in range(6):
                    values=paired[(label,p)];check(set(values)==set(roles),variant+' pair roles')
                    ratios={m:values[roles[1]][m]/values[roles[0]][m] for m in METRICS}
                    saved=expected_cases[label]['pairs'][p]
                    for m,v in ratios.items():eq(v,saved['ratios'][m],variant+' pair ratio '+m)
                    pairs.append(ratios)
                medians={m:statistics.median(p[m] for p in pairs) for m in METRICS}
                for m,v in medians.items():eq(v,expected_cases[label]['median_ratios'][m],variant+' median '+m)
                result_case={'ratios':medians,'pairs':pairs,'passed':expected_cases[label]['passed'],'quality':expected_cases[label]['reporting_gates_passed']}
                combined_cases.setdefault(label,{})[panel]=result_case
            record['memory_modes'][panel]={label+'|'+role:v for (label,role),v in memory.items()}
        record['cases']=combined_cases
    report['studies'][variant]=record

report['checks']=checks;report['errors']=errors
OUTPUT.write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps({'checks':checks,'errors':errors[:20],'total_errors':len(errors),
    'studies':{n:{'rows':s['measured_rows'],'durable_reopen':s['durable_reopen'],
        'time_cap_rows':len(s['time_cap_rows']),'low_sample_rows':len(s['low_sample_rows'])}for n,s in report['studies'].items()}}))

raise SystemExit(1 if errors else 0)
