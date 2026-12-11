#!/usr/bin/env python3
"""Independently recompute the frozen completion-count measurements from the original ZIP.

No product execution, imported runner analysis, trace deletion or AA correction.
The separate source audit owns compilation, exact oracles and recovery evidence.
"""
import argparse
from collections import defaultdict
from datetime import datetime, timezone
import hashlib
import json
import math
from pathlib import Path
import random
import statistics
import zipfile


PREFIX = "completion-count-performance-evidence/"
EXPECTED_ZIP = "c787f2c6f8242def7c989f707ffb0065a8bcb6cc46b0a98612cc95a8d285c59c"
CHECKS = 0


def require(value, message):
    global CHECKS
    CHECKS += 1
    if not value:
        raise AssertionError(message)


def close(actual, expected, message):
    require(type(actual) in (float, int) and math.isfinite(actual)
            and math.isclose(actual, expected, rel_tol=1e-9, abs_tol=1e-6), message)


def quantile(histogram, count, percent):
    rank = math.ceil(count * percent / 100)
    accumulated = 0
    for ns, frequency in histogram:
        accumulated += frequency
        if accumulated >= rank:
            return ns / 1000
    raise AssertionError("histogram rank absent")


def planned(protocol):
    cases = [(path, mode, workload) for path in protocol['paths']
             for mode in protocol['modes'] for workload in protocol['workloads']]
    rng = random.Random(protocol['seed'])
    plan = []
    for block in range(protocol['blocks_per_panel']):
        shuffled = cases.copy()
        rng.shuffle(shuffled)
        for case in shuffled:
            order = ['parent', 'peer'] if (block + cases.index(case)) % 2 == 0 else ['peer', 'parent']
            for role in order:
                plan.append(dict(block=block, path=case[0], mode=case[1], workload=case[2],
                                 catalog_state='as-is', role=role))
    return plan


def validate(row, protocol):
    r = row['result']
    n = r['samples']
    require(row['exit_code'] == 0 and r['status'] == 'ok', 'failed cell')
    require(type(n) is int and n >= protocol['min_samples_per_cell'], 'sample minimum')
    require(r['seconds'] >= protocol['seconds_per_cell'], 'duration minimum')
    for key in ('path', 'mode', 'workload', 'catalog_state'):
        require(r[key] == row[key], 'cell identity ' + key)
    require(r['protocol'] == 'RESP2' and r['connections'] == 1 and r['pipeline'] == 1,
            'public connection contract')
    require(r['requested_seconds'] == protocol['seconds_per_cell']
            and r['requested_min_samples'] == protocol['min_samples_per_cell'], 'requested limits')
    require(r['warmup_samples'] == protocol['warmup_samples'] and r['cold_samples'] == 1,
            'warmup/cold scope')
    require(r['validated_measured_commands'] == n and r['validated_cold_commands'] == 1
            and r['validated_warmup_commands'] == protocol['warmup_samples'], 'validation counts')
    require(r['all_replies_verified'] is True and r['final_state_verified'] is True,
            'reply/terminal verification')
    close(r['commands_per_second'], n / r['seconds'], 'throughput formula')
    hist = r['latency_histogram_ns_count']
    require(bool(hist), 'histogram empty')
    last = -1
    total = 0
    time_sum = 0
    for ns, frequency in hist:
        require(type(ns) is int and ns > last and type(frequency) is int and frequency > 0,
                'sorted unique histogram with positive frequencies')
        last = ns
        total += frequency
        time_sum += ns * frequency
    require(total == n, 'histogram count')
    require(time_sum <= math.ceil(r['seconds'] * 1e9) + 1, 'latency sum within elapsed')
    for percent, field in ((50, 'p50_us'), (99, 'p99_us'), (100, 'max_us')):
        close(r[field], quantile(hist, n, percent), field + ' nearest rank')
    require(r['p99_report_min_samples'] == 10000 and r['p99_sample_count_gate'] == (n >= 10000),
            'P99 sample qualification')
    clocks = r['process_cpu_samples_ns']
    for owner in ('target', 'driver'):
        before, after = clocks[owner + '_before'], clocks[owner + '_after']
        require(type(before) is int and type(after) is int and 0 <= before <= after,
                owner + ' CPU chronology')
        require(r[owner + '_cpu_ns'] == after - before, owner + ' CPU delta')
    close(r['cpu_ns_per_op'], r['target_cpu_ns'] / n, 'target CPU/op')
    close(r['driver_cpu_ns_per_op'], r['driver_cpu_ns'] / n, 'driver CPU/op')
    for phase in ('memory_before', 'memory_after', 'driver_memory_before', 'driver_memory_after'):
        memory = r[phase]
        require(type(memory['rss_kib']) is int and type(memory['pss_kib']) is int
                and memory['rss_kib'] >= memory['pss_kib'] > 0, phase + ' observed RSS/PSS')
    if row['path'] == 'embedded':
        require(r['driver_pid'] == r['target_pid'], 'embedded CPU owner')
    else:
        require(r['driver_pid'] != r['target_pid'] and r['tcp_pid_verified_by_info'] is True,
                'TCP owned server identity')
    count = 32 if row['workload'] == 'fcall_calls' else 0
    require(r['internal_incr_per_command'] == count, 'native INCRs per script')
    require(r['loop_iterations'] == (10000 if row['workload'] == 'evalsha_loop' else 0), 'pure loop size')
    final = (str((n + 33) * count) if count else
             '0123456789abcdef0123456789abcdef' if row['workload'] == 'get' else '0')
    require(r['final_value'] == final and r['final_value_bytes'] == len(final.encode())
            and r['final_value_sha1'] == hashlib.sha1(final.encode()).hexdigest(), 'acknowledged terminal bytes')
    require(set(r['lifecycle']) == {'before_prepare','after_prepare','after_cold','scope'}, 'three main lifecycle observations')
    for value in r['lifecycle'].values():
        if isinstance(value,dict):
            for owner in ('target','driver'):
                observe_memory(value[owner + '_memory'])
                integer(value[owner + '_process_cpu_ns'], 'phase CPU')
    integer(r['cold_command_ns'], 'cold single latency',1)
    require(r['setup_seconds'] >= 0 and r['warmup_seconds'] >= 0,'nonnegative observed setup')
    started, finished = datetime.fromisoformat(row['started']), datetime.fromisoformat(row['finished'])
    require((finished - started).total_seconds() + 0.000002 >= r['seconds'], 'cell wall contains measured interval')
    return started, finished


def aggregate(rows):
    groups = defaultdict(lambda: defaultdict(dict))
    for row in rows:
        key = (row['path'], row['mode'], row['workload'])
        pair = groups[key][row['block']]
        require(row['role'] not in pair, 'duplicate role')
        pair[row['role']] = row['result']
    records = []
    for key, blocks in sorted(groups.items()):
        require(set(blocks) == set(range(6)), 'six complete blocks')
        ratios = defaultdict(list)
        observations = []
        for block, pair in sorted(blocks.items()):
            require(set(pair) == {'parent', 'peer'}, 'both pair roles')
            parent, peer = pair['parent'], pair['peer']
            for metric in ('commands_per_second', 'cpu_ns_per_op', 'p99_us', 'cold_command_ns', 'setup_seconds'):
                ratios[metric].append(peer[metric] / parent[metric])
            for metric in ('rss_kib', 'pss_kib'):
                ratios[metric].append(peer['memory_after'][metric] / parent['memory_after'][metric])
            driver_weight = 1 if key[0] == 'tcp' else 0
            ratios['total_cpu_ns_per_op'].append(
                (peer['cpu_ns_per_op'] + driver_weight * peer['driver_cpu_ns_per_op']) /
                (parent['cpu_ns_per_op'] + driver_weight * parent['driver_cpu_ns_per_op']))
            observations.append({'block': block, 'parent_samples': parent['samples'],
                                 'peer_samples': peer['samples']})
        medians = {k: statistics.median(v) for k, v in ratios.items()}
        records.append({'path': key[0], 'mode': key[1], 'workload': key[2],
                        'paired_ratios': dict(ratios), 'paired_medians': medians,
                        'faster_pairs': sum(x > 1 for x in ratios['commands_per_second']),
                        'less_cpu_pairs': sum(x < 1 for x in ratios['cpu_ns_per_op']),
                        'sample_counts': observations,
                        'parent_medians': {m: statistics.median(v['parent'][m] for v in blocks.values()) for m in ('commands_per_second','cpu_ns_per_op','p99_us')},
                        'peer_medians': {m: statistics.median(v['peer'][m] for v in blocks.values()) for m in ('commands_per_second','cpu_ns_per_op','p99_us')},
                        'all_samples_at_least_10000': all(min(x['parent_samples'], x['peer_samples']) >= 10000
                                                         for x in observations)})
    return records


def integer(value, name, minimum=0):
    require(type(value) is int and value >= minimum, name)
    return value


def observe_memory(value):
    rss=integer(value['rss_kib'],'RSS',1);pss=integer(value['pss_kib'],'PSS',1)
    require(rss>=pss,'RSS at least PSS');integer(value['threads'],'threads',1)


def check_histogram(lane, active_ns, floor):
    n=integer(lane['samples'],'positive samples',floor)
    histogram=lane['latency_histogram_ns_count'];total=0;weighted=0;last=-1
    require(bool(histogram),'nonempty raw histogram')
    for ns,freq in histogram:
        integer(ns,'strict unique histogram bin',last+1);integer(freq,'positive bin count',1)
        last=ns;total+=freq;weighted+=ns*freq
    require(total==n and weighted<=math.ceil(active_ns)+1,'full histogram mass/elapsed bounds')
    for pct,name in [(50,'p50_us'),(99,'p99_us'),(100,'max_us')]:close(lane[name],quantile(histogram,n,pct),'raw '+name)
    require(lane['p99_report_min_samples']==10000 and lane['p99_sample_count_gate']==(n>=10000),'tail qualification')
    integer(lane['latency_sample_capacity_bytes'],'retained sample capacity',n*8)
    return n


def extra_plan(p,kind):
    output=[]
    if kind=='startup':
        cases=[(path,mode) for path in p['startup']['paths'] for mode in p['modes']]
        for index,(path,mode) in enumerate(cases):
            for block in range(6):
                roles=['parent','peer'] if (index+block)%2==0 else ['peer','parent']
                output.extend(dict(path=path,mode=mode,block=block,role=role) for role in roles)
    else:
        cases=[(mode,resp) for mode in p['modes'] for resp in p['concurrent']['protocols']]
        rng=random.Random(p['seed'])
        for block in range(6):
            order=cases.copy();rng.shuffle(order)
            for mode,resp in order:
                roles=['parent','peer'] if (cases.index((mode,resp))+block)%2==0 else ['peer','parent']
                output.extend(dict(mode=mode,protocol=resp,block=block,role=role) for role in roles)
    return output


def concurrent(row,p):
    r=row['result'];require(r['schema']=='pr158.lua-completion-interference.v1' and r['status']=='ok','concurrent result identity')
    require(r['mode']==row['mode'] and r['protocol']==row['protocol'] and r['label']==row['role'] and r['connections']==2 and r['pipeline']==1,'actual concurrent owner/mode/stream')
    require(r['requested_seconds']==5 and r['requested_min_samples_per_lane']==1000 and r['warmup_samples_per_lane']==32 and r['cold_samples_per_lane']==1,'concurrent requested budget')
    elapsed=integer(r['shared_elapsed_ns'],'full concurrent shared interval',5_000_000_000)
    source=p['concurrent']['lua_source'];require(r['lua_source_utf8']==source and r['lua_source_sha1']==hashlib.sha1(source.encode()).hexdigest(),'concurrent source bytes')
    require(r['lua_expected_sum']==sum(range(1,257))==32896,'independent Lua recurrence')
    require(r['ordinary_value_hex']==p['concurrent']['ordinary_value'].encode().hex(),'ordinary payload')
    counts={};metrics={}
    for name in ('ordinary','lua'):
        lane=r[name];start=integer(lane['start_after_shared_start_ns'],'lane start');end=integer(lane['finish_since_shared_start_ns'],'lane end',start+1)
        require(end<=elapsed,'lane ended within shared interval')
        close(lane['active_seconds'],(end-start)/1e9,'lane elapsed')
        require(end>=5_000_000_000 and lane['active_seconds']>0 and lane['all_replies_verified'] is True,'shared-deadline lane duration and responses')
        n=check_histogram(lane,end-start,1000);counts[name]=n
        require(lane['validated_commands']==n,'lane acknowledged count')
        close(lane['commands_per_second'],n/lane['active_seconds'],'lane throughput')
        for metric in ['commands_per_second','p99_us','max_us']:metrics[name+'.'+metric]=lane[metric]
        metrics[name+'.samples']=n
    total=sum(counts.values());require(r['total_completed_commands']==total,'combined ACK denominator')
    require(r['lua_final_value']==r['lua']['final_counter']==33+counts['lua'] and r['lua']['cold_and_warmup_counter']==33 and r['ordinary']['final_counter'] is None,'actual final native counter')
    for key in ['final_state_verified','ordinary_final_value_verified','lua_final_value_verified','quit_replies_verified','tcp_pid_verified_by_info']:require(r[key] is True,'verification '+key)
    require(r['target_pid']==row['server']['pid'] and r['driver_pid']!=r['target_pid'],'distinct verified CPU owners')
    clocks=r['process_cpu_samples_ns'];deltas={}
    for who,key in [('target','server_cpu_ns'),('driver','driver_total_cpu_ns')]:
        a=integer(clocks[who+'_before'],'CPU before');b=integer(clocks[who+'_after'],'CPU after',a);deltas[who]=b-a
        require(r[key]==b-a,'CPU interval arithmetic')
    for name,value in [('server_cpu_ns_per_total_op',deltas['target']/total),('driver_cpu_ns_per_total_op',deltas['driver']/total),('total_cpu_ns_per_total_op',sum(deltas.values())/total)]:
        close(r[name],value,name);metrics[name]=value
    names=['before_prepare','after_prepare','after_cold','before_measure','after_measure','after_close'];require(set(r['lifecycle'])==set(names),'all concurrent phases retained')
    for name in names:
        v=r['lifecycle'][name]
        for who in ['target','driver']:
            observe_memory(v[who+'_memory']);integer(v[who+'_process_cpu_ns'],'phase process CPU')
            for key in ['rss_kib','pss_kib','threads']:metrics[name+'.'+who+'.'+key]=v[who+'_memory'][key]
    for name in ['prepare_ns','warmup_ns','ordinary_cold_ns','lua_cold_ns','connection_close_ns']:metrics[name]=integer(r[name],name)
    require(row['server']['normal_shutdown'] is True and row['server']['exit_code']==0,'concurrent normal shutdown')
    return metrics


def startup(row):
    r=row['result'];metrics={}
    if row['path']=='embedded':
        require(r['schema']=='pr158.lua-startup.v1' and r['status']=='ok' and r['lua_used'] is False and r['ping_verified'] is True and r['mode']==row['mode'],'embedded startup identity')
        for phase in ['store_construction','runtime_construction','connection_construction','first_ping','connection_close','runtime_close']:
            v=r[phase];wall=integer(v['wall_ns'],phase+' wall');a=integer(v['process_cpu_before_ns'],phase+' CPU before');b=integer(v['process_cpu_after_ns'],phase+' CPU after',a)
            require(v['process_cpu_ns']==b-a,'startup CPU delta');metrics[phase+'.wall_ns']=wall;metrics[phase+'.cpu_ns']=b-a
        for stage in ['memory_before_store','memory_after_runtime','memory_after_ping','memory_after_close']:
            observe_memory(r[stage])
            for key in ['rss_kib','pss_kib','threads']:metrics[stage+'.'+key]=r[stage][key]
    else:
        require(r['status']=='closed' and r['normal_shutdown'] is True and r['exit_code']==0 and r['ping_reply_hex']=='2b504f4e470d0a','TCP startup and exit')
        times=[integer(r[x],x) for x in ['before_spawn_ns','after_spawn_ns','ready_ns','before_shutdown_ns','closed_ns']]
        require(times==sorted(times),'TCP startup chronology')
        require(r['spawn_to_public_ready_ns']==times[2]-times[0] and r['shutdown_ns']==times[4]-times[3],'TCP startup clock deltas')
        metrics.update(spawn_to_public_ready_ns=r['spawn_to_public_ready_ns'],shutdown_ns=r['shutdown_ns'])
        for field in ['Rss','Pss']:
            vals=[int(line.split()[1]) for line in r['smaps_after_ready'].splitlines() if line.startswith(field+':')]
            require(len(vals)==1 and vals[0]>0,'one memory observation');metrics[field.lower()+'_kib']=vals[0]
        threads=[int(line.split()[1]) for line in r['status_after_ready'].splitlines() if line.startswith('Threads:')]
        require(len(threads)==1 and threads[0]>0,'one thread observation');metrics['threads']=threads[0]
        before=sum(r['child_cpu_before'].values());after=sum(r['child_cpu_after'].values());require(after>=before,'child lifetime CPU chronology');metrics['lifetime_children_cpu_seconds']=after-before
    return metrics


def pair_extras(rows,values,fields):
    groups=defaultdict(lambda:defaultdict(dict))
    for row,value in zip(rows,values):
        case=tuple(row[x] for x in fields);block=row['block'];require(row['role'] not in groups[case][block],'extra unique role');groups[case][block][row['role']]=value
    output=[]
    for case,blocks in sorted(groups.items()):
        require(set(blocks)==set(range(6)),'extra six blocks');ratios=defaultdict(list);raw=[]
        for block,pair in sorted(blocks.items()):
            require(set(pair)=={'parent','peer'} and set(pair['parent'])==set(pair['peer']),'complete equal metric roles')
            raw.append({'block':block,**pair})
            for key in pair['parent']:
                a,b=pair['parent'][key],pair['peer'][key];ratios[key].append(b/a if a else None)
        output.append({'case':dict(zip(fields,case)),'pairs':raw,'paired_ratios':dict(ratios),'paired_medians':{k:statistics.median(v) if None not in v else None for k,v in ratios.items()}})
    require(len(output)==6,'six complete extra cases');return output


def main():
    parser=argparse.ArgumentParser(description=__doc__);parser.add_argument('--archive',type=Path,required=True);parser.add_argument('--output',type=Path,required=True);args=parser.parse_args()
    out={'valid':False,'errors':[],'scope':'Independent histogram/CPU/timing/paired/AA/lifecycle metrics only; separate source/oracle audit required'}
    try:
        with args.archive.open('rb') as f:digest=hashlib.file_digest(f,'sha256').hexdigest()
        require(digest==EXPECTED_ZIP,'exact original ZIP digest')
        with zipfile.ZipFile(args.archive) as z:
            require(z.testzip() is None,'all archive CRCs');require(len(z.namelist())==len(set(z.namelist())),'unique member names')
            m=json.loads(z.read(PREFIX+'manifest.json'));p=m['completion_protocol']
            require(m['status']=='complete' and m['completion_ab_started'] is True and m['frozen_binaries_unchanged'] is True,'complete wrapper')
            require(p['parent_commit']=='e87a0011000a51d958f6ed5e1c817c24e2a9faba' and p['candidate_commit']=='d5d228eece661e71526b4154a62ac390d3458260','frozen pair')
            require(p['paths']==['embedded','tcp'] and p['modes']==['memory','write','sync'] and p['workloads']==['get','eval_const','evalsha_loop','fcall_const','fcall_calls'],'complete frozen main lattice')
            require(p['blocks_per_panel']==6 and p['seconds_per_cell']==5 and p['min_samples_per_cell']==1000 and p['warmup_samples']==32 and p['seed']==15805,'original sampling contract')
            require(p['profile']=={'CARGO_INCREMENTAL':'0','CARGO_PROFILE_RELEASE_OPT_LEVEL':'3','CARGO_PROFILE_RELEASE_LTO':'off','CARGO_PROFILE_RELEASE_DEBUG':'0','CARGO_PROFILE_RELEASE_CODEGEN_UNITS':'128'},'declared profile unchanged')
            panels={};plan=planned(p);require(len(plan)==360,'30 cases times six two-arm pairs')
            for tag in ['aa','ab']:
                folder=PREFIX+'completion-'+tag+'-main/'
                require(json.loads(z.read(folder+'plan.json'))==plan,'balanced randomized plan unchanged')
                with z.open(folder+'runs.jsonl') as f:rows=[json.loads(line) for line in f]
                require(len(rows)==360,'complete main measurements');times=[]
                for i,(r,want) in enumerate(zip(rows,plan)):
                    require(r['cell']==i and all(r[k]==v for k,v in want.items()),'exact main row/order')
                    times.append(validate(r,p))
                require(all(a[1]<=b[0] for a,b in zip(times,times[1:])),'main cells never overlap')
                cases=aggregate(rows);require(len(cases)==30,'all main paired cases')
                panels[tag]={'main':{'cases':cases,'cells':len(rows),'first':rows[0]['started'],'last':rows[-1]['finished'],'below_10k':sum(r['result']['samples']<10000 for r in rows)}}
                for kind,fields,validator in [('concurrent',('mode','protocol'),lambda r:concurrent(r,p)),('startup',('path','mode'),startup)]:
                    prefix=PREFIX+'completion-'+tag+'-extra/'
                    wanted=extra_plan(p,kind);require(json.loads(z.read(prefix+kind+'-plan.json'))==wanted,'extra original plan')
                    with z.open(prefix+kind+'.jsonl') as f:extra=[json.loads(line) for line in f]
                    require(len(extra)==72,'all extra raw rows');values=[]
                    for i,(r,want) in enumerate(zip(extra,wanted)):
                        require(r['cell']==i and all(r[k]==v for k,v in want.items()),'extra exact plan/order');values.append(validator(r))
                    panels[tag][kind]={'cases':pair_extras(extra,values,fields),'cells':len(extra)}
                    if kind=='concurrent':panels[tag][kind]['below_10k']={lane:sum(r['result'][lane]['samples']<10000 for r in extra) for lane in ['ordinary','lua']}
                print(json.dumps({'metric_panel':tag,'validated_main':360,'validated_concurrent':72,'validated_startup':72,'checks':CHECKS}),flush=True)
            commands={c['name']:c for c in m['commands']}
            aa=['completion-aa-extra','completion-aa-main','completion-aa-main-analysis','completion-aa-main-lifecycle','completion-aa-extra-analysis']
            ab=['completion-ab-extra','completion-ab-main']
            dt=datetime.fromisoformat
            require(all(commands[n]['exit_code']==0 for n in aa+ab),'actual successful AA/AB wrapper stages')
            require(max(dt(commands[n]['finished']) for n in aa)<=min(dt(commands[n]['started']) for n in ab),'all AA and gates before any AB')
            failures=[];bounds=p['aa_bounds_peer_over_parent']
            for case in panels['aa']['main']['cases']:
                for metric,(lo,hi) in bounds.items():
                    v=case['paired_medians'][metric]
                    if not lo<=v<=hi:failures.append({'kind':'main','case':{x:case[x] for x in ['path','mode','workload']},'metric':metric,'median':v})
            for case in panels['aa']['concurrent']['cases']:
                for lane in ['ordinary','lua']:
                    for metric in ['commands_per_second','p99_us']:
                        v=case['paired_medians'][lane+'.'+metric];lo,hi=bounds[metric]
                        if not lo<=v<=hi:failures.append({'kind':'concurrent','case':case['case'],'metric':lane+'.'+metric,'median':v})
                for metric in ['server_cpu_ns_per_total_op','total_cpu_ns_per_total_op']:
                    v=case['paired_medians'][metric];lo,hi=bounds['cpu_ns_per_op']
                    if not lo<=v<=hi:failures.append({'kind':'concurrent','case':case['case'],'metric':metric,'median':v})
            require(not failures,'original AA gates actually passed: '+str(failures))
            out.update(valid=True,archive={'bytes':args.archive.stat().st_size,'sha256':digest,'members':len(z.namelist())},all_aa_before_any_ab=True,AA_failures=failures,panels=panels,original_status=m['status'],started=m['started'],finished=m['finished'])
    except Exception as error:out['errors'].append(repr(error))
    out['checks']=CHECKS;args.output.write_text(json.dumps(out,indent=2,sort_keys=True)+'\n')
    print(json.dumps({k:out.get(k) for k in ['valid','checks','errors','archive','all_aa_before_any_ab']}));return 0 if out['valid'] else 1


if __name__=='__main__':raise SystemExit(main())
