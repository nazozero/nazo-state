#!/usr/bin/env python3
"""Recompute the root report's printed tables from raw JSONL; no engine execution.

This deliberately does not import historical current-source/ELF checkers.
Measured sources and all input data remain read-only.
"""
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import re
import statistics

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
REPORT = ROOT/'REPORT.zh_CN.md'
RESULTS = ROOT/'hardware/results'


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read(path):
    return json.loads(path.read_text())


def require(condition, text):
    if not condition:
        raise ValueError(text)


def markdown_tables(text):
    blocks, current = [], []
    for line in text.splitlines()+['']:
        if line.startswith('|'):
            current.append([x.strip() for x in line.strip().strip('|').split('|')])
        elif current:
            require(all(set(x) <= set('-: ') for x in current[1]), 'Markdown separator')
            blocks.append((current[0], current[2:]))
            current = []
    return blocks


def main():
    text = REPORT.read_text()
    report_hash = digest(REPORT)
    tables = markdown_tables(text)
    require(len(tables) == 7, 'exactly seven quantitative main tables')
    expected_counts = {'c1-throughput':210, 'c1-latency':75,
        'c2-native-throughput':294, 'c2-native-latency':147,
        'c2-external-throughput':288, 'c2-external-latency':288,
        'c2-census-plain':75, 'c2-census-counted':25,
        'c3-baseline-shards-throughput':126, 'c3-baseline-shards-latency':63,
        'c3-baseline-default-external-throughput':48, 'c3-baseline-default-external-latency':48}
    datasets, inputs = {}, []
    failures, counts, details = [], Counter(), []
    for name, wanted in expected_counts.items():
        directory = RESULTS/name
        rows = [json.loads(line) for line in (directory/'runs.jsonl').read_text().splitlines()]
        require(len(rows) == wanted, 'raw row count '+name)
        completion_path = directory/('completion.json' if 'external' in name else 'verification.json')
        completion = read(completion_path)
        require(completion.get('run_sha256', completion.get('runs_sha256')) == digest(directory/'runs.jsonl'),
                'completion/raw digest '+name)
        require(completion.get('rows', completion.get('completed_runs')) == wanted, 'completion row count '+name)
        flags = [completion[k] for k in ['sources_unchanged','binary_unchanged','runner_unchanged','all_bindings_unchanged']
                 if k in completion]
        require(flags and all(v is True for v in flags), 'successful archived completion '+name)
        datasets[name] = rows
        inputs.append({'campaign':name, 'rows':len(rows), 'runs_sha256':digest(directory/'runs.jsonl'),
                       'completion_sha256':digest(completion_path)})
    require(sum(expected_counts.values()) == 1687, '1,687 new rows')
    counts['completed_matrices'] = len(datasets)
    counts['raw_rows'] = sum(map(len, datasets.values()))
    summaries = {name: read(HERE/name) for name in ['c1-independent-summary.json',
        'c2-native-independent-summary.json', 'c3-baseline-shards-independent-summary.json',
        'c2-external-independent-summary.json', 'c2-census-independent-summary.json']}

    def repeats(rows, expected=3):
        require(len(rows) == expected, 'configuration repeat count')
        ids = [r.get('rep', r.get('repetition')) for r in rows]
        require(sorted(ids) == list(range(expected)), 'distinct complete repetitions')
        return rows

    def range_check(metric, values, context):
        expected = {'min':min(values),'median':statistics.median(values),'max':max(values)}
        for stat, wanted in expected.items():
            actual = metric[stat]
            counts['range_values_checked'] += 1
            if not math.isclose(actual, wanted, rel_tol=1e-12, abs_tol=1e-9):
                failures.append({'context':context+' '+stat, 'printed_or_archived':actual,'recomputed':wanted})

    def cell(table, row, column, values, scale=1, integer=False, name=''):
        wanted = statistics.median(values)/scale
        formatted = str(int(wanted)) if integer else f'{wanted:.3f}'
        actual = tables[table][1][row][column]
        counts['formatted_table_cells'] += 1
        counts['printed_table_numbers'] += 1
        if actual != formatted:
            failures.append({'context':name, 'printed_or_archived':actual,'recomputed':formatted})

    def composite(table, row, column, triples, name):
        wanted = ' / '.join(str(int(statistics.median(v))) for v in triples)
        actual = tables[table][1][row][column]
        counts['formatted_table_cells'] += 1
        counts['printed_table_numbers'] += len(triples)
        if actual != wanted:
            failures.append({'context':name,'printed_or_archived':actual,'recomputed':wanted})

    def native_values(campaign, kind, work, metric, n=65536, shards=None):
        rows = repeats([r for r in datasets[campaign] if r['kind']==kind and r['workload']==work and r['keys']==n
                        and (shards is None or r['observation']['shards']==shards)])
        def value(r):
            result = r['observation']['data']['result']
            if metric=='ns_per_operation': return result['elapsed_ns']/result['operations']
            if metric=='cpu_ns_per_operation': return result['process_cpu_ns']/result['operations']
            return result['latency'][metric]
        values = [value(r) for r in rows]
        source = ('c1-independent-summary.json' if campaign.startswith('c1-') else
                  'c2-native-independent-summary.json' if campaign.startswith('c2-') else
                  'c3-baseline-shards-independent-summary.json')
        group = [g for g in summaries[source]['groups'] if g['phase']==('latency' if campaign.endswith('latency') else 'throughput')
                 and g['kind']==kind and g['workload']==work and g['keys']==n
                 and (shards is None or g.get('shards')==shards)]
        require(len(group)==1, 'one linked native range group')
        range_check(group[0]['metrics'][metric],values,f'{campaign}/{kind}/{work}/{n}/{shards}/{metric}')
        return values

    work = ['read','miss','ttl-read','renew','churn','tx2','sparse-expire']
    engines = ['baseline','box-direct','arena-direct','direct-native','grouped-64','grouped-256']
    require(tables[0][0][1:]==engines and [r[0] for r in tables[0][1]]==work, 'native table labels')
    for i,w in enumerate(work):
        for j,kind in enumerate(engines,1):
            cell(0,i,j,native_values('c2-native-throughput',kind,w,'ns_per_operation'),name=f'native {kind}/{w}')
    require([r[0] for r in tables[1][1]]==work,'native tail row labels')
    for i,w in enumerate(work):
        for j,kind in enumerate(['baseline','grouped-64'],1):
            values=[native_values('c2-native-latency',kind,w,q) for q in ['p95_ns','p99_ns','p999_ns']]
            composite(1,i,j,values,f'native tails {kind}/{w}')
    require([r[0] for r in tables[2][1]]==['64','256','1024'],'C3 shard labels')
    for i,shards in enumerate([64,256,1024]):
        for j,w in enumerate(['read','miss','tx2','sparse-expire'],1):
            cell(2,i,j,native_values('c3-baseline-shards-throughput','baseline',w,'ns_per_operation',shards=shards),name=f'C3 {shards}/{w}')
        cell(2,i,5,native_values('c3-baseline-shards-throughput','baseline','sparse-expire','cpu_ns_per_operation',shards=shards),name=f'C3 CPU {shards}')
        composite(2,i,6,[native_values('c3-baseline-shards-latency','baseline','sparse-expire',q,shards=shards)
                         for q in ['p95_ns','p99_ns','p999_ns']],f'C3 tail {shards}')

    def external_values(campaign, engine, threads, distribution, workload, metric):
        rows=repeats([r for r in datasets[campaign] if r['engine']==engine and r['threads']==threads
                      and r['distribution']==distribution and r['workload']==workload])
        values=[]
        for row in rows:
            m=row['report']['measurement']
            require(m['errors']==0 and m['successful_operations']==m['attempted_operations'],'completed external ops')
            if metric=='operations_per_second': value=m['successful_operations']/m['elapsed_seconds']
            elif metric=='cpu_ns_per_operation': value=m['client_cpu_seconds']*1e9/m['successful_operations']
            else: value=m['latency'][metric]
            values.append(value)
        group=[g for g in summaries['c2-external-independent-summary.json']['summaries'] if g['campaign']==campaign
               and g['engine']==engine and g['threads']==threads and g['distribution']==distribution and g['workload']==workload]
        require(len(group)==1,'one linked external range group')
        range_check(group[0]['ranges'][metric],values,f'{campaign}/{engine}/{threads}/{distribution}/{workload}/{metric}')
        return values

    external_engines=['baseline','box-direct','arena-direct','direct-native','grouped-swiss','kevy']
    require(tables[3][0][1:]==external_engines,'full external column labels')
    require(len(tables[3][1])==16,'all external workload/distribution/worker combinations')
    for i,row in enumerate(tables[3][1]):
        threads,distribution,workload=[x.strip() for x in row[0].split('/')]
        for j,engine in enumerate(external_engines,1):
            values=external_values('c2-external-throughput',engine,int(threads),distribution,workload,'operations_per_second')
            cell(3,i,j,values,scale=1e6,name=f'external16 {row[0]}/{engine}')
    for i,row in enumerate(tables[4][1]):
        threads,distribution,workload=row[0].split('/')
        engine=row[1]
        cell(4,i,2,external_values('c2-external-throughput',engine,int(threads),distribution,workload,'cpu_ns_per_operation'),name=f'external CPU {row[0]}/{engine}')
        composite(4,i,3,[external_values('c2-external-latency',engine,int(threads),distribution,workload,q)
                         for q in ['p95_ns','p99_ns','p999_ns']],f'external tail {row[0]}/{engine}')
    require(tables[5][0][1:]==['read','mixed50','write','ttl_read'],'external256 workload columns')
    for i,row in enumerate(tables[5][1]):
        threads,distribution=[x.strip() for x in row[0].split('/')]
        for j,workload in enumerate(tables[5][0][1:],1):
            cell(5,i,j,external_values('c3-baseline-default-external-throughput','baseline',int(threads),distribution,workload,'operations_per_second'),scale=1e6,name=f'external256 {row[0]}/{workload}')

    balances=[]
    for row in datasets['c2-census-counted']:
        phases=row['observation']['phases']
        delta={field:phases[-1]['allocator_after'][field]-phases[0]['allocator_after'][field]
               for field in ['requested_live_bytes','usable_live_bytes']}
        require(delta=={'requested_live_bytes':0,'usable_live_bytes':0},'counted final allocator balance')
        balances.append(delta)
    counts['counted_balances_back_to_baseline']=len(balances)
    lifecycle=[]
    for i,row in enumerate(tables[6][1]):
        shape,total=[x.strip() for x in row[0].split('/')]
        n=int(total.replace(',',''))//2
        kind=row[1]
        counted=repeats([r for r in datasets['c2-census-counted'] if r['kind']==kind and r['shape']==shape and r['keys']==n],1)[0]
        phases=counted['observation']['phases']; zero=phases[0]['allocator_after']
        values=[phases[3]['allocator_after']['requested_live_bytes']-zero['requested_live_bytes'],
                phases[3]['allocator_after']['usable_live_bytes']-zero['usable_live_bytes'],
                phases[4]['allocator_after']['requested_live_bytes']-zero['requested_live_bytes']]
        summary=[g for g in summaries['c2-census-independent-summary.json']['lifecycle_groups']
                 if g['mode']=='counted' and g['kind']==kind and g['shape']==shape and g['keys']==n][0]
        fields=['requested_after_growth_minus_no_store_bytes','usable_after_growth_minus_no_store_bytes','requested_after_remove_minus_no_store_bytes']
        for j,(value,field) in enumerate(zip(values,fields),2):
            cell(6,i,j,[value],scale=2**20,name=f'census {shape}/{kind}/{field}')
            range_check(summary['metrics'][field],[value],f'census counted {shape}/{kind}/{field}')
        plain=repeats([r for r in datasets['c2-census-plain'] if r['kind']==kind and r['shape']==shape and r['keys']==n])
        plain.sort(key=lambda r:r['repetition'])
        sums=[sum(p['wall_ns'] for p in r['observation']['phases'][1:]) for r in plain]
        cell(6,i,5,sums,scale=1e6,name=f'census sum-before-median {shape}/{kind}')
        summary=[g for g in summaries['c2-census-independent-summary.json']['lifecycle_groups']
                 if g['mode']=='plain' and g['kind']==kind and g['shape']==shape and g['keys']==n][0]
        range_check(summary['metrics']['action_phases_wall_ns'],sums,f'census plain lifecycle {shape}/{kind}')
        lifecycle.append({'shape':shape,'kind':kind,'initial_keys':n,'repeat_paid_phase_sums_ns':sums,
                          'median_ms':statistics.median(sums)/1e6})

    section4=text.split('## 4.')[1].split('## 5.')[0]
    ordinary=next(line for line in section4.splitlines() if line.startswith('65,536'))
    expected=[]
    for workload in ['read','miss']:
        for kind in ['box-old','box-direct','arena-old','arena-direct','baseline']:
            expected.append(f"{statistics.median(native_values('c1-throughput',kind,workload,'ns_per_operation')):.3f}")
    actual=re.findall(r'\d+\.\d+',ordinary)
    require(actual==expected,'all ten C1 ordinary/negative prose numbers')
    hot=next(line for line in section4.splitlines() if line.startswith('u64 正向'))
    hot_values=re.search(r'hot read：(.+?)。',hot).group(1)
    expected=[f"{statistics.median(native_values('c1-throughput',kind,'hot','ns_per_operation')):.3f}"
              for kind in ['box-old','box-narrow','arena-old','arena-narrow','baseline']]
    require(re.findall(r'\d+\.\d+',hot_values)==expected,'all five C1 prepared hot numbers')
    tail=re.search(r'arena direct miss 的 P99.9 (\d+) ns 高于 old (\d+) ns；Box narrow hot 的 (\d+) ns 高于 old (\d+) ns',hot)
    expected=[str(int(statistics.median(native_values('c1-latency',kind,workload,'p999_ns'))))
              for kind,workload in [('arena-direct','miss'),('arena-old','miss'),('box-narrow','hot'),('box-old','hot')]]
    require(list(tail.groups())==expected,'all four C1 tail prose numbers')
    widths={kind:{r['observation']['data']['hint']['hint_width_bytes'] for r in datasets['c1-throughput']
                  if r['kind']==kind and r['workload']=='hot'}
            for kind in ['box-old','box-narrow','arena-old','arena-narrow']}
    require(widths=={'box-old':{48},'box-narrow':{32},'arena-old':{40},'arena-narrow':{32}},'measured u64 hint widths')
    counts['c1_prose_time_numbers']=19
    counts['c1_measured_width_cases']=4
    for kind,workload,wanted in [('grouped-256','miss',20698),('grouped-64','tx2',21480)]:
        values=native_values('c2-native-latency',kind,workload,'p999_ns')
        require(wanted==max(values),'retained adverse P99.9 run '+kind+'/'+workload)
    counts['adverse_tail_prose_values']=2

    prediction_keys=set()
    for name,rows in datasets.items():
        if 'external' not in name: continue
        for row in rows:
            r=row['report']; c=r['config']
            require(c['keys']==65536 and c['payload']==64 and c['hot_keys']==64,'external input dimensions')
            require(r['warmup_ops_per_worker']==20000,'external warmup budget')
            require(r['ops_per_worker']==(100000 if name.endswith('latency') else 3000000),'external measured budget')
            require(c['shards']==(256 if name.startswith('c3') else 16),'matched external shard declaration')
            prediction_keys.add((c['keys'],c['payload'],c['threads'],c['seed'],int(c['hot']),c['hot_keys'],r['ops_per_worker'],r['warmup_ops_per_worker']))
    replay_steps=sum(k[2]*(k[6]+k[7]) for k in prediction_keys)
    # The frozen independent checker also admitted four short smoke traces:
    # N=128, operations=256, warmup=64, threads={1,4}, hot={false,true}.
    smoke_steps=(256+64)*(1+4)*2
    require(len(prediction_keys)==24 and replay_steps+smoke_steps==94203200,'reported independent oracle step count')
    require(read(HERE/'c2-external-independent-checks.json')['replay']['independent_worker_steps']==replay_steps+smoke_steps,'bound prior oracle receipt')
    require(digest(REPORT)==report_hash,'report remained unchanged during review')
    require(counts['printed_table_numbers']==340 and counts['formatted_table_cells']==276,'complete main-table coverage')
    receipt={'reviewer':'lookup_controls; non-author of the root report; census and strengthened lookup API author disclosed',
             'scope':'Raw numerical report audit only; no benchmark, oracle replay, compilation or historical current-source checker executed.',
             'report_sha256':report_hash,'checker_sha256':digest(Path(__file__)),
             'all_numeric_checks_passed':not failures,'counts':dict(counts),'failures':failures,
             'table_numeric_values':[42,42,24,96,60,16,60],'input_matrices':inputs,
             'range_files':{name:digest(HERE/name) for name in summaries},
             'lifecycle_method':'sum the five paid phases within each plain run, then median of three sums; exclude no-store timer baseline',
             'lifecycle_recomputed':lifecycle,
             'units':{'MiB':2**20,'M_completed_ops_per_second':10**6,'ns_per_ms':10**6},
             'oracle_steps_from_configs_plus_frozen_smoke':replay_steps+smoke_steps,
             'limitations':['Raw duration vectors absent: percentile values checked against stored per-run quantiles, not reconstructed.',
                            'Inherited historical #37 count and source/proof/CI/novelty assertions are outside this numerical-table audit.',
                            'The fat-str 40B claim is a frozen implementation/layout-test statement, not a u64 hardware raw-row measurement.'],
             'navigation_note':'External range references in the report are prose-only; direct links to the existing external summary JSON/CSV would improve reviewability.'}
    output=HERE/'report-numerical-checks.json'
    output.write_text(json.dumps(receipt,ensure_ascii=False,indent=2)+'\n')
    print(json.dumps({'all_numeric_checks_passed':not failures,'counts':dict(counts),'failures':failures,
                      'report_sha256':report_hash,'receipt':str(output)},ensure_ascii=False,indent=2))
    if failures: raise SystemExit(1)


if __name__=='__main__':
    main()
