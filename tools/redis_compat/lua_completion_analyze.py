#!/usr/bin/env python3
"""Fail-closed audit of every lifecycle and interference observation."""
import argparse
import hashlib
import json
import math
import random
from pathlib import Path
import statistics

from lua_completion_ci import load_protocol, require
from lua_evalsha_gate import response
from lua_research_analyze import histogram_quantiles, matches_number


def integer(value, label, minimum=0):
    require(type(value) is int and value >= minimum, label + ' is not an observed integer')
    return value


def snapshot(value):
    for owner in ('target', 'driver'):
        integer(value[owner + '_process_cpu_ns'], owner + ' CPU')
        for field in ('rss_kib', 'pss_kib', 'threads'):
            integer(value[owner + '_memory'][field], owner + ' ' + field, 1)


def validate_lane(lane, p, elapsed_ns):
    count = integer(lane['samples'], 'lane samples', p['min_samples_per_cell'])
    require(lane['validated_commands'] == count and lane['all_replies_verified'] is True, 'unverified lane responses')
    active = lane['active_seconds']
    require(type(active) in (int,float) and math.isfinite(active) and active > 0, 'invalid lane duration')
    matches_number(lane['commands_per_second'], count/active, 'lane throughput')
    start = integer(lane['start_after_shared_start_ns'], 'lane start')
    finish = integer(lane['finish_since_shared_start_ns'], 'lane finish')
    require(start < finish <= elapsed_ns and abs((finish-start)/1e9-active) < 0.001, 'lane chronology inconsistent')
    for field,value in zip(('p50_us','p99_us','max_us'), histogram_quantiles(lane['latency_histogram_ns_count'],count)):
        matches_number(lane[field],value/1000,field)
    require(sum(ns*count for ns,count in lane['latency_histogram_ns_count']) <= math.ceil(active*1e9)+1, 'acknowledged latency sum exceeds lane active time')
    require(lane['p99_report_min_samples']==10000 and lane['p99_sample_count_gate']==(count>=10000),'P99 reporting gate inconsistent')
    integer(lane['latency_sample_capacity_bytes'],'sample storage',count*8)
    return count


def validate_concurrent(row,p):
    r=row['result']; elapsed=integer(r['shared_elapsed_ns'],'shared elapsed',p['seconds_per_cell']*1_000_000_000)
    require(r['schema']=='pr158.lua-completion-interference.v1' and r['status']=='ok'
        and r['label']==row['role'] and r['mode']==row['mode'] and r['protocol']==row['protocol']
        and r['path']=='tcp' and r['workload']=='get_with_lua' and r['connections']==2 and r['pipeline']==1,'concurrent identity differs')
    require(r['requested_seconds']==p['seconds_per_cell'] and r['requested_min_samples_per_lane']==p['min_samples_per_cell']
        and r['warmup_samples_per_lane']==p['warmup_samples'] and r['cold_samples_per_lane']==1,'concurrent timing differs')
    for field in ('prepare_ns','warmup_ns','ordinary_cold_ns','lua_cold_ns','connection_close_ns'):
        integer(r[field],field)
    source=p['concurrent']['lua_source']
    require(r['lua_source_utf8']==source and r['lua_source_sha1']==hashlib.sha1(source.encode()).hexdigest()
        and r['lua_expected_sum']==p['concurrent']['expected_sum']
        and r['ordinary_value_hex']==p['concurrent']['ordinary_value'].encode().hex(),'concurrent source/value differs')
    ordinary=validate_lane(r['ordinary'],p,elapsed); lua=validate_lane(r['lua'],p,elapsed); total=ordinary+lua
    require(r['total_completed_commands']==total and r['lua_final_value']==1+p['warmup_samples']+lua
        and r['lua']['final_counter']==r['lua_final_value'] and r['ordinary']['final_counter'] is None
        and r['lua']['cold_and_warmup_counter']==1+p['warmup_samples'],'acknowledged terminal count differs')
    require(r['final_state_verified'] is True and r['ordinary_final_value_verified'] is True
        and r['lua_final_value_verified'] is True and r['quit_replies_verified'] is True
        and r['tcp_pid_verified_by_info'] is True and r['target_pid']==row['server']['pid'],'terminal/connection/server identity incomplete')
    clocks=r['process_cpu_samples_ns']; deltas={}
    for owner,field in [('target','server_cpu_ns'),('driver','driver_total_cpu_ns')]:
        before=integer(clocks[owner+'_before'],'CPU before');after=integer(clocks[owner+'_after'],'CPU after',before)
        deltas[owner]=after-before;require(r[field]==deltas[owner],'CPU total differs from raw clocks')
    for field,value in [('server_cpu_ns_per_total_op',deltas['target']/total),('driver_cpu_ns_per_total_op',deltas['driver']/total),
        ('total_cpu_ns_per_total_op',(deltas['target']+deltas['driver'])/total)]:matches_number(r[field],value,field)
    require(set(r['lifecycle'])=={'before_prepare','after_prepare','after_cold','before_measure','after_measure','after_close'},'missing lifecycle phase')
    for stage in r['lifecycle'].values():snapshot(stage)
    require(row['server']['normal_shutdown'] is True and row['server']['exit_code']==0,'server normal close absent')
    if row['mode']=='memory':require(row['reopen'] is None,'Memory incorrectly claims reopen')
    else:
        re=row['reopen']; require(re['verified'] is True and re['server']['normal_shutdown'] is True,'normal recovery missing')
        require(response(bytes.fromhex(re['lua_reply_hex']))==str(r['lua_final_value']).encode()
            and response(bytes.fromhex(re['ordinary_reply_hex']))==p['concurrent']['ordinary_value'].encode(),'raw reopened values differ')
    metrics={f'{lane}.{name}':r[lane][name] for lane in ('ordinary','lua') for name in ('commands_per_second','p99_us','max_us')}
    for name in ('server_cpu_ns_per_total_op','driver_cpu_ns_per_total_op','total_cpu_ns_per_total_op','ordinary_cold_ns','lua_cold_ns','prepare_ns','connection_close_ns'):
        metrics[name]=r[name]
    for stage,value in r['lifecycle'].items():
        for owner in ('target','driver'):
            for key in ('rss_kib','pss_kib','threads'):metrics[f'{stage}.{owner}.{key}']=value[owner+'_memory'][key]
    return metrics


def validate_startup(row):
    r=row['result'];metrics={}
    if row['path']=='embedded':
        require(r['schema']=='pr158.lua-startup.v1' and r['status']=='ok' and r['mode']==row['mode']
            and r['lua_used'] is False and r['ping_verified'] is True,'embedded startup incomplete')
        for phase in ('store_construction','runtime_construction','connection_construction','first_ping','connection_close','runtime_close'):
            v=r[phase];integer(v['wall_ns'],phase);require(v['process_cpu_after_ns']-v['process_cpu_before_ns']==v['process_cpu_ns'],phase+' CPU differs')
            metrics[phase+'.wall_ns']=v['wall_ns'];metrics[phase+'.cpu_ns']=v['process_cpu_ns']
        for stage in ('memory_before_store','memory_after_runtime','memory_after_ping','memory_after_close'):
            for key in ('rss_kib','pss_kib','threads'):metrics[stage+'.'+key]=integer(r[stage][key],stage+' '+key,1)
    else:
        require(r['status']=='closed' and r['normal_shutdown'] is True and r['exit_code']==0
            and response(bytes.fromhex(r['ping_reply_hex']))==('simple',b'PONG'),'TCP startup/close incomplete')
        require(r['before_spawn_ns']<=r['after_spawn_ns']<=r['ready_ns']<=r['before_shutdown_ns']<=r['closed_ns'],'TCP lifecycle order invalid')
        require(r['spawn_to_public_ready_ns']==r['ready_ns']-r['before_spawn_ns'] and r['shutdown_ns']==r['closed_ns']-r['before_shutdown_ns'],'TCP lifecycle durations differ')
        metrics={'spawn_to_public_ready_ns':r['spawn_to_public_ready_ns'],'shutdown_ns':r['shutdown_ns']}
        for field in ('Rss','Pss'):
            values=[int(x.split()[1]) for x in r['smaps_after_ready'].splitlines() if x.startswith(field+':')]
            require(len(values)==1,'missing TCP startup memory');metrics[field.lower()+'_kib']=values[0]
        values=[int(x.split()[1]) for x in r['status_after_ready'].splitlines() if x.startswith('Threads:')]
        require(len(values)==1,'missing startup threads');metrics['threads']=values[0]
        metrics['lifetime_children_cpu_seconds']=sum(r['child_cpu_after'].values())-sum(r['child_cpu_before'].values())
    return metrics


def paired(rows, metrics, case_fields, blocks, limits=None):
    groups={}
    for row,values in zip(rows,metrics):
        key=tuple(row[field] for field in case_fields);pair=(key,row['block'])
        require(row['role'] not in groups.setdefault(pair,{}),'duplicate paired role')
        groups[pair][row['role']]=values
    cases=sorted({key for key,_ in groups});result=[]
    for case in cases:
        pairs=[]
        for block in range(blocks):
            v=groups.get((case,block),{});require(set(v)=={'parent','peer'},'missing paired role/block')
            require(v['parent'].keys()==v['peer'].keys(),'metric inventory differs')
            ratios={key: v['peer'][key]/value if value else None for key,value in v['parent'].items()}
            pairs.append({'block':block,'parent':v['parent'],'peer':v['peer'],'ratios':ratios})
        medians={key:statistics.median([pair['ratios'][key] for pair in pairs])
            if all(pair['ratios'][key] is not None for pair in pairs) else None for key in pairs[0]['ratios']}
        gate={}
        if limits:
            for key,(low,high) in limits.items():
                value=medians[key];require(value is not None and math.isfinite(value),'AA metric missing')
                gate[key]={'median_peer_over_parent':value,'lower':low,'upper':high,'passed':low<=value<=high}
        result.append({'case':dict(zip(case_fields,case)),'pairs':pairs,'median_peer_over_parent':medians,
            'aa_metrics':gate,'aa_passed':all(x['passed'] for x in gate.values()) if gate else None})
    return result


def audit(folder,p):
    folder=Path(folder);meta=json.loads((folder/'metadata.json').read_text());complete=json.loads((folder/'complete.json').read_text())
    require(meta['schema']=='pr158.completion-extra.v1' and meta['protocol']==p and meta['comparison'] in ('AA','AB'),'extra protocol differs')
    require(complete['status']=='complete' and complete['startup_cells']==72 and complete['concurrent_cells']==72,'extra stage incomplete')
    for name,identity in meta['identities'].items():
        wanted=p['parent_commit'] if name=='parent' or meta['comparison']=='AA' else p['candidate_commit']
        require(identity['commit']==wanted,'extra role commit differs')
    outputs={}
    for kind,fields,validator in [('startup',('path','mode'),validate_startup),('concurrent',('mode','protocol'),lambda row:validate_concurrent(row,p))]:
        plan=json.loads((folder/(kind+'-plan.json')).read_text());rows=[json.loads(line) for line in (folder/(kind+'.jsonl')).read_text().splitlines()]
        require(len(plan)==len(rows)==72,'extra cell inventory differs')
        expected_plan=[]
        if kind=='startup':
            cases=[(path,mode) for path in p['startup']['paths'] for mode in p['modes']]
            for ordinal,(path,mode) in enumerate(cases):
                for block in range(6):
                    order=['parent','peer'] if (ordinal+block)%2==0 else ['peer','parent']
                    expected_plan.extend({'path':path,'mode':mode,'block':block,'role':role} for role in order)
        else:
            cases=[(mode,resp) for mode in p['modes'] for resp in p['concurrent']['protocols']]
            rng=random.Random(p['seed'])
            for block in range(6):
                shuffled=cases.copy();rng.shuffle(shuffled)
                for mode,resp in shuffled:
                    order=['parent','peer'] if (block+cases.index((mode,resp)))%2==0 else ['peer','parent']
                    expected_plan.extend({'mode':mode,'protocol':resp,'block':block,'role':role} for role in order)
        require(plan==expected_plan,'extra prospective plan/order was changed')
        metrics=[]
        for index,(expected,row) in enumerate(zip(plan,rows)):
            require(row['cell']==index and all(row[key]==value for key,value in expected.items()),'planned order differs')
            metrics.append(validator(row))
        limits=None
        if kind=='concurrent' and meta['comparison']=='AA':
            limits={f'{lane}.{metric}':p['aa_bounds_peer_over_parent'][metric] for lane in ('ordinary','lua') for metric in ('commands_per_second','p99_us')}
            limits.update({metric:p['aa_bounds_peer_over_parent']['cpu_ns_per_op'] for metric in ('server_cpu_ns_per_total_op','total_cpu_ns_per_total_op')})
        outputs[kind]=paired(rows,metrics,fields,6,limits)
        require(len(outputs[kind])==6,'missing extra cases')
    failed=[case['case'] for case in outputs['concurrent'] if case['aa_passed'] is False]
    return {'valid':True,'comparison':meta['comparison'],'directory':str(folder),**outputs,
        'aa_gate':{'ab_allowed':not failed,'failed_cases':failed,'policy':'same-ELF full six-pair gates; no retries or subtraction'} if meta['comparison']=='AA' else None,
        'p99_descriptive_cells':sum(not json.loads(line)['result'][lane]['p99_sample_count_gate'] for line in (folder/'concurrent.jsonl').read_text().splitlines() for lane in ('ordinary','lua'))}


def audit_main(folder,p):
    folder=Path(folder);meta=json.loads((folder/'metadata.json').read_text());plan=json.loads((folder/'plan.json').read_text())
    rows=[json.loads(line) for line in (folder/'runs.jsonl').read_text().splitlines()]
    require(len(plan)==len(rows)==p['main_cells_per_panel'],'main lifecycle inventory differs')
    args=meta['arguments']
    require(args['paths']==','.join(p['paths']) and args['modes']==','.join(p['modes'])
        and args['workloads']==','.join(p['workloads']) and args['blocks']==p['blocks_per_panel']
        and args['seconds']==p['seconds_per_cell'] and args['min_samples']==p['min_samples_per_cell']
        and args['warmup_samples']==p['warmup_samples'] and args['seed']==p['seed'],'main frozen arguments differ')
    metrics=[]
    for index,(expected,row) in enumerate(zip(plan,rows)):
        require(row['cell']==index and all(row[key]==value for key,value in expected.items()),'main plan/order differs')
        r=row['result'];require(r['seconds']>=p['seconds_per_cell'] and r['samples']>=p['min_samples_per_cell'],'main measured window incomplete')
        lifecycle=r['lifecycle'];require(set(lifecycle)=={'before_prepare','after_prepare','after_cold','scope'},'main lifecycle phase absent')
        values={'cold_command_ns':r['cold_command_ns'],'setup_seconds':r['setup_seconds']}
        for stage in ('before_prepare','after_prepare','after_cold'):
            snapshot(lifecycle[stage])
            for owner in ('target','driver'):
                for field in ('rss_kib','pss_kib','threads'):values[f'{stage}.{owner}.{field}']=lifecycle[stage][owner+'_memory'][field]
        for stage in ('memory_before','memory_after','driver_memory_before','driver_memory_after'):
            for field in ('rss_kib','pss_kib','threads'):values[f'{stage}.{field}']=integer(r[stage][field],stage+' '+field,1)
        metrics.append(values)
    cases=paired(rows,metrics,('path','mode','workload'),p['blocks_per_panel'])
    require(len(cases)==p['main_case_count'],'missing main lifecycle cases')
    return {'valid':True,'directory':str(folder),'comparison':'AA' if meta['aa'] else 'AB','cases':cases,
        'scope':'phase memory/thread snapshots and single cold/setup observations; no cold P99; CPU snapshots include instrumentation and are retained but not called isolated phase CPU'}


def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--protocol',type=Path,required=True)
    parser.add_argument('--input',type=Path,action='append');parser.add_argument('--main-input',type=Path);parser.add_argument('--output',type=Path,required=True)
    args=parser.parse_args();out={'valid':False,'errors':[],'panels':[]}
    try:
        p=load_protocol(args.protocol)
        require(bool(args.input) != bool(args.main_input),'select extra or main analysis')
        if args.main_input:
            out.update(audit_main(args.main_input,p))
        else:
            out['panels']=[audit(folder,p) for folder in args.input]
        out['valid']=True
        if len(out['panels'])==1:out.update(out['panels'][0])
        elif out['panels']:
            require([x['comparison'] for x in out['panels']]==['AA','AB'],'combined extra comparison must preserve AA then AB')
            require(out['panels'][0]['aa_gate']['ab_allowed'],'AB exists despite failed AA')
    except BaseException as error:out['valid']=False;out['errors'].append(repr(error))
    args.output.parent.mkdir(parents=True,exist_ok=True);args.output.write_text(json.dumps(out,indent=2,sort_keys=True)+'\n')
    return 0 if out['valid'] else 1

if __name__=='__main__':raise SystemExit(main())
