#!/usr/bin/env python3
"""Read-only repeat audit. Activity and memory composition are descriptive, not new gates."""
import argparse
from collections import defaultdict
import json
from pathlib import Path, PurePosixPath
import statistics
import sys
import zipfile

sys.dont_write_bytecode=True
import audit_base as base

RUN_ID='48774323348'
SELECTED={
    'tracking':['none-tcp4-p16-resp2','peer-tcp4-p16-resp2','self-tcp4-p16-resp2',
                'peer-tcp4-p16-resp3','mixed50-peer','write-mixed50-peer','sync-mixed50-peer'],
    'array':['mget-n4-wire32768-resp2','mget-n8-wire32768-resp2','mget-n16-wire32768-resp2',
             'mget-n8-wire65536-resp3','tcp4-mget-n8-wire32768','tcp4-mget-n9-wire32768',
             'mget-n8-below-entry-32764'],
}
SMOKES={'tracking':['none-tcp-p1-resp2','peer-tcp4-p16-resp2','self-tcp4-p16-resp2'],
        'array':['mget-n8-wire32768-resp2','mget-n9-wire32768-resp2','mget-n8-below-entry-32764']}
SMAPS_FIELDS=('Pss','Pss_Anon','Pss_File','Pss_Shmem','Anonymous','AnonHugePages',
              'Private_Clean','Private_Dirty','Shared_Clean','Shared_Dirty','Swap','SwapPss')


def cpus(raw):
    result=set()
    for token in raw.split(','):
        values=[int(v) for v in token.split('-')]
        result.update(range(values[0],values[-1]+1))
    return result


def parse_stat(raw):
    opening=raw.index('(');closing=raw.rindex(')')
    suffix=raw[closing+1:].split()
    if closing<=opening or len(suffix)<20:
        raise ValueError('truncated proc stat record')
    # Remaining fields start at field 3, so field N is indexed N-3.
    return {'tid':int(raw[:opening].strip()),'comm':raw[opening+1:closing],'state':suffix[0],
            'utime_ticks':int(suffix[14-3]),'stime_ticks':int(suffix[15-3]),
            'starttime_ticks':int(suffix[22-3])}


def smaps(raw):
    result={}
    for line in raw.splitlines():
        parts=line.split()
        if len(parts)==3 and parts[0].endswith(':') and parts[2]=='kB':
            result[parts[0][:-1]]=int(parts[1])
    return result


class RepeatAudit(base.Audit):
    def __init__(self,evidence,repo,run_id):
        super().__init__(evidence,repo)
        self.run_id=run_id
        self.activities=[]
        self.memory=[]

    def note(self,category,message,path=''):
        # These two first-round evidence limits were explicitly addressed in d87.
        if message.startswith('No raw server CPU boundary counters') or message.startswith('Normal successful WAL is hashed then deleted; a hard timeout/archive failure'):
            return
        super().note(category,message,path)

    def provenance(self,declaration,result):
        super().provenance(declaration,result)
        study,topology=declaration['study'],declaration['topology']
        self.check((study,topology) in {('tracking','isolated'),('tracking','two-reactor-smt'),('array','isolated')},'undeclared repeat job','declaration.json')
        self.check(declaration['schema']=='pr158-session-c-repeat-v1','unexpected repeat schema','declaration.json')
        self.check(declaration['loop_time_budget_ms']==12000 and declaration['max_wal_mib']==512 and declaration['minimum_timed_seconds']==840,'repeat loop/WAL/duration contract differs','declaration.json')
        self.check([v['label'] for v in declaration['cases']]==SELECTED[study],'repeat performance selection/order differs','declaration.json')
        self.check([v['label'] for v in declaration['smokes']]==SMOKES[study],'inherited functional smoke selection differs','declaration.json')
        self.check(self.run_id in str(self.e.remote_root),'artifact does not belong to expected repeat run','declaration.json')
        resource=declaration['resources']
        self.check(resource['topology']==topology and resource['server_maxclients']==5,'topology/maxclients metadata differs','declaration.json')
        groups={}
        for cpu in resource['allowed']:
            group=tuple(sorted(cpus(resource['thread_sibling_groups'][str(cpu)])))
            self.check(cpu in group,'CPU is absent from its sibling group','declaration.json')
            groups.setdefault(group,[]).append(cpu)
        ordered=sorted((sorted(values) for values in groups.values()),key=lambda values:values[0])
        if topology=='isolated':
            expected=([ordered[0][0]],[ordered[1][0]])
        else:
            paired=[group for group in ordered if len(group)>=2]
            expected=([group[0] for group in paired[:2]],[group[1] for group in paired[:2]])
            self.check(len(paired)>=2 and (resource['cpu_quota_cores'] is None or resource['cpu_quota_cores']>=2),'SMT prerequisite is not met','declaration.json')
        self.check((resource['server_cpus'],resource['client_cpus'])==expected,'actual masks differ from declared physical selection','declaration.json')
        if study=='tracking':
            expected_geometry=[('get','memory','none',2),('get','memory','peer',2),('get','memory','self',2),
                               ('get','memory','peer',3),('mixed50','memory','peer',2),
                               ('mixed50','write','peer',2),('mixed50','sync','peer',2)]
            for case,(workload,mode,state,protocol) in zip(declaration['cases'],expected_geometry):
                self.check(all(case[k]==v for k,v in dict(workload=workload,mode=mode,tracking_state=state,
                    resp_version=protocol,surface='tcp4',pipeline=16,keys=64,value_bytes=32,mget_keys=1).items()),
                    'tracking workload geometry differs from frozen selection','declaration.json')
        else:
            expected_geometry=[(4,8182,2,'tcp'),(8,4087,2,'tcp'),(16,2039,2,'tcp'),(8,8183,3,'tcp'),
                               (8,4087,2,'tcp4'),(9,3632,2,'tcp4'),(8,4086,2,'tcp')]
            for case,(width,value,protocol,surface) in zip(declaration['cases'],expected_geometry):
                self.check(all(case[k]==v for k,v in dict(workload='mget',mode='memory',tracking_state='disabled',
                    resp_version=protocol,surface=surface,pipeline=1,keys=32,value_bytes=value,mget_keys=width).items()),
                    'array workload geometry differs from frozen selection','declaration.json')
        self.note('scope','Each study/topology/runner is a separate experiment; no estimator combines layouts or first-round observations','declaration.json')

    def check_smaps(self,sample,path):
        fields=smaps(sample['smaps_rollup_raw'])
        self.check(fields==sample['smaps_rollup_kib'],'stored smaps fields differ from raw text',path)
        self.check(fields.get('Pss')==sample['pss_kib'],'Pss does not match recorded pss_kib',path)
        return fields

    def check_threads(self,snapshot,resource,mode,path):
        topology=resource['topology']
        wanted=['nazo-io-0','nazo-io-1'] if topology=='two-reactor-smt' and mode not in ('write','write-group') else []
        threads=snapshot['threads']
        self.check(not snapshot['read_errors'],'recorded thread read errors',path)
        self.check(snapshot['topology']==topology and snapshot['server_cpus']==resource['server_cpus'] and snapshot['effective_mode']==mode,'thread snapshot scenario differs',path)
        self.check(snapshot['started_monotonic_ns']<=snapshot['finished_monotonic_ns'],'thread observation time reversed',path)
        self.check(snapshot['clock_ticks_per_second']>0,'invalid thread counter clock resolution',path)
        workers=[v for v in threads if v['comm'].startswith('nazo-io-')]
        self.check(sorted(v['comm'] for v in workers)==wanted,'observed I/O thread names do not match the original runtime gate',path)
        main=[v for v in threads if v['tid']==snapshot['pid']]
        self.check(len(main)==1 and main[0]['affinity']==resource['server_cpus'],'main service affinity mismatch',path)
        if wanted:
            self.check(all(len(v['affinity'])==1 for v in workers) and sorted(cpu for v in workers for cpu in v['affinity'])==sorted(resource['server_cpus']),'I/O threads are not pinned one per declared server CPU',path)
        for thread in threads:
            actual=parse_stat(thread['stat_raw'])
            self.check(actual==thread['stat'] and actual['tid']==thread['tid'],'thread stat fields differ from raw text/TID',path)
        validation=snapshot['validation']
        self.check(validation['valid'] and not validation['errors'] and validation['observed_io_workers']==workers,'stored thread validation does not describe its snapshot',path)
        self.check(validation['expected_reactors']==(2 if wanted else 1),'stored reactor count differs',path)
        return workers

    def row(self,row,config,path):
        quality=super().row(row,config,path)
        self.check(config['milliseconds']==5000 and config['loop_time_budget_ms']==12000 and config['max_wal_mib']==512,'runtime panel budgets differ',path)
        resource=config['resources'];topology=resource['topology']
        self.check(row['observed_topology']==topology,'row topology differs',path)
        server=row['server_boundary_samples']
        before,after=server['before'],server['after']
        cpu=after['cpu_ns']-before['cpu_ns']
        duration=(server['wall_end_monotonic_ns']-server['wall_start_monotonic_ns'])/1e9
        self.check(cpu>=0 and cpu==server['server_cpu_ns'],'raw service CPU counter difference differs',path)
        self.check(base.close(row['cpu_ns'],cpu/row['commands']),'server CPU/command differs from raw counter delta',path)
        self.check(duration>0 and base.close(duration,server['wall_seconds']),'coordinated wall duration differs from raw endpoints',path)
        if row['clients']==4:
            self.check(base.close(row['seconds'],duration),'TCP4 throughput denominator differs from coordinated wall',path)
        self.check(all(row[k]==after[k] for k in ('rss_kib','pss_kib','peak_rss_kib')),'reported memory endpoint differs from raw server sample',path)
        raw=self.e.receipt_relative({'path':row['raw_evidence']})
        retained=[v for v in self.e.names(raw+'/') if v.endswith('/storage-manifest.json')]
        if len(retained)==1:
            root=str(PurePosixPath(retained[0]).parent)
            self.check(self.e.json(root+'/server-boundaries.json')==server,'raw server boundary file differs from row',path)
            self.check(self.e.json(root+'/server-threads.json')==row['server_thread_observations'],'raw thread file differs from row',path)
        snapshots=row['server_thread_observations']
        first,last=snapshots['before'],snapshots['after']
        workers_before=self.check_threads(first,resource,row['effective_mode'],path)
        workers_after=self.check_threads(last,resource,row['effective_mode'],path)
        self.check(first['pid']==last['pid']==server['pid'],'server PID differs across raw boundaries',path)
        self.check(server['pid'] not in {client['pid'] for client in row['client_boundary_samples']},'server and driver PID identities overlap',path)
        self.check(first['finished_monotonic_ns']<=server['wall_start_monotonic_ns'] and last['started_monotonic_ns']>=server['wall_end_monotonic_ns'],'thread observation overlaps the original coordinated wall interval',path)
        self.check(first['clock_ticks_per_second']==last['clock_ticks_per_second'],'thread CPU counter resolution changed',path)
        signature=lambda rows:[(v['tid'],v['comm'],v['affinity']) for v in rows]
        self.check(signature(workers_before)==signature(workers_after),'original I/O TID/name/affinity stability gate failed',path)
        previous={v['tid']:v for v in first['threads']}
        activity=[]
        for thread in last['threads']:
            old=previous.get(thread['tid'])
            if old is None:
                activity.append({'tid':thread['tid'],'comm':thread['comm'],'status':'not_in_before_snapshot'})
                continue
            a,b=old['stat'],thread['stat']
            if a['starttime_ticks']!=b['starttime_ticks']:
                activity.append({'tid':thread['tid'],'comm':thread['comm'],'status':'starttime_changed_cpu_delta_unresolved'})
                continue
            ticks=(b['utime_ticks']-a['utime_ticks'])+(b['stime_ticks']-a['stime_ticks'])
            activity.append({'tid':thread['tid'],'comm':thread['comm'],'status':'paired' if ticks>=0 else 'counter_decreased',
                             'utime_delta_ticks':b['utime_ticks']-a['utime_ticks'],
                             'stime_delta_ticks':b['stime_ticks']-a['stime_ticks'],'cpu_delta_ticks':ticks,
                             'cpu_seconds':ticks/first['clock_ticks_per_second'],
                             'affinity_before':old['affinity'],'affinity_after':thread['affinity']})
        named=[v for v in activity if v['comm'].startswith('nazo-io-')]
        self.activities.append({'panel_kind':config['kind'],'case':row['case']['label'],'ordinal':row['ordinal'],
            'pair':row['pair'],'role':row['role'],'topology':topology,'effective_mode':row['effective_mode'],
            'clock_ticks_per_second':first['clock_ticks_per_second'],'threads':activity,'io_workers':named,
            'io_workers_with_positive_tick_delta':sum(v.get('cpu_delta_ticks',0)>0 for v in named),
            'process_cpu_seconds':cpu/1e9,'coordinated_wall_seconds':duration,
            'thread_window_outer_seconds':(last['finished_monotonic_ns']-first['started_monotonic_ns'])/1e9,
            'new_performance_gate':False})
        a=self.check_smaps(before,path);b=self.check_smaps(after,path)
        client_fields=[]
        for client in row['client_boundary_samples']:
            self.check_smaps(client['before'],path)
            client_fields.append(self.check_smaps(client['after'],path))
        self.memory.append({'panel_kind':config['kind'],'case':row['case']['label'],'ordinal':row['ordinal'],
            'pair':row['pair'],'role':row['role'],'server_before':{k:a.get(k) for k in SMAPS_FIELDS},
            'server_after':{k:b.get(k) for k in SMAPS_FIELDS},
            'server_change_kib':{k:b[k]-a[k] if k in a and k in b else None for k in SMAPS_FIELDS},
            'client_after_sum':{k:sum(v[k] for v in client_fields) if all(k in v for v in client_fields) else None for k in SMAPS_FIELDS},
            'server_pss_component_rounding_residual_kib':b['Pss']-sum(b[k] for k in ('Pss_Anon','Pss_File','Pss_Shmem')) if all(k in b for k in ('Pss_Anon','Pss_File','Pss_Shmem')) else None})
        return quality

    def memory_summary(self):
        groups=defaultdict(list)
        for row in self.memory:
            if row['panel_kind']!='smoke':
                groups[(row['panel_kind'],row['case'],row['role'])].append(row)
        summaries=[]
        for (panel,case,role),rows in groups.items():
            fields={}
            for name in SMAPS_FIELDS:
                values=[v['server_after'][name] for v in rows if v['server_after'][name] is not None]
                fields[name]={'observed_count':len(values),'values_kib':values,
                              'min_kib':min(values) if values else None,'median_kib':statistics.median(values) if values else None,
                              'max_kib':max(values) if values else None}
            modes=defaultdict(list)
            for row in rows:
                modes[row['server_after']['AnonHugePages']].append({'pair':row['pair'],'ordinal':row['ordinal'],
                    **{k:row['server_after'][k] for k in ('Pss','Pss_Anon','Pss_File','Pss_Shmem','Anonymous')}})
            summaries.append({'panel_kind':panel,'case':case,'role':role,'fields':fields,
                              'grouped_by_observed_anon_hugepages_kib':[{'AnonHugePages':key,'observations':value} for key,value in modes.items()]})
        return summaries

    def run(self):
        report=super().run()
        declaration=self.e.json('declaration.json')
        report.update(schema='session-c-independent-repeat-audit-v1',expected_run_id=self.run_id,
                      topology=declaration['topology'],thread_activity=self.activities,
                      memory_composition_rows=self.memory,memory_composition_summary=self.memory_summary(),
                      automatic_performance_acceptance=False,cross_layout_or_first_round_pooling=False)
        failures=[]
        for path in self.e.names():
            if not path.endswith('/failure.json'):
                continue
            directory=str(PurePosixPath(path).parent)
            failure={'path':path,'failure':self.e.json(path),'performance_sample':False}
            for name in ('server-threads.json','server-boundaries.json','client-boundaries.json'):
                relative=directory+'/'+name
                if self.e.exists(relative):failure[name]=self.e.json(relative)
            failure['wal_members']=[{'path':name,**self.e.metadata(name)} for name in self.e.names(directory+'/') if name.endswith('.wal')]
            failures.append(failure)
        report['retained_attempt_failures']=failures
        self.note('limitation','Thread stat deltas use a wider outside-observation window and coarse kernel ticks; no equality with process CPU, nonzero/balance gate, or per-worker command attribution is inferred')
        self.note('limitation','A positive reactor CPU delta proves CPU activity, not that a particular connection/command ran there; a zero tick delta is below recorded resolution, not proof of no execution')
        self.note('limitation','PSS fields describe observed mapping/accounting modes. Missing fields remain missing; composition/bimodality does not automatically identify the production change as the cause')
        self.note('scope','Successful WAL cleanup remains deliberate. The repeat workflow includes perf-storage/** for unarchived partial failures; verify actual ZIP inventory before claiming full failure retention')
        return report


def early_failure(root):
    inventory=root/'artifact-inventory.json'
    data=json.loads(inventory.read_text()) if inventory.exists() else None
    names=[v['path'] for v in data['members']] if data else [str(v.relative_to(root)) for v in root.rglob('*') if v.is_file()]
    if any(PurePosixPath(name).is_absolute() or '..' in PurePosixPath(name).parts or '\\' in name for name in names):
        raise ValueError('unsafe artifact member path')
    if any(v=='declaration.json' or v.endswith('/declaration.json') for v in names):
        return None
    candidates=[v for v in names if v=='result.json' or v.endswith('/result.json')]
    if len(candidates)!=1:
        return None
    path=root.joinpath(*PurePosixPath(candidates[0]).parts)
    if path.exists():
        observed=json.loads(path.read_text())
    elif data:
        with zipfile.ZipFile(data['archive']) as archive:
            if archive.getinfo(candidates[0]).file_size>base.MAX_READ:
                raise ValueError('oversized early failure report')
            observed=json.loads(archive.read(candidates[0]))
    else:
        return None
    return {'schema':'session-c-independent-repeat-audit-v1','published_commit':base.PUBLISHED,
            'study':observed.get('study'),'topology':observed.get('topology'),
            'audit_status':'pre_declaration_failure_retained','recorded_status':observed.get('status'),
            'recorded_failure':observed.get('failure'),'automatic_performance_acceptance':False,
            'scope':'No declaration or performance rows exist; no topology/build/performance success is inferred'}


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('artifact',type=Path)
    parser.add_argument('--repo',type=Path,required=True)
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--run-id',default=RUN_ID)
    args=parser.parse_args()
    root=args.artifact.resolve();output=args.output.resolve()
    if output.is_relative_to(root):
        raise ValueError('audit output must be outside immutable evidence')
    report=early_failure(root)
    if report is None:
        audit=RepeatAudit(base.Evidence(root),args.repo,args.run_id)
        try:
            report=audit.run()
        except (KeyError,ValueError,OSError,IndexError,base.subprocess.CalledProcessError) as error:
            report={'schema':'session-c-independent-repeat-audit-v1','audit_status':'audit_incomplete',
                    'error':type(error).__name__+': '+str(error),'findings':audit.findings,
                    'checks':audit.check_count,'automatic_performance_acceptance':False}
    output.parent.mkdir(parents=True,exist_ok=True)
    output.write_text(json.dumps(report,indent=2,allow_nan=False)+'\n')
    print(json.dumps({key:report.get(key) for key in ('study','topology','recorded_status','audit_status','checks')}))
    return int(report['audit_status'] in ('integrity_errors','audit_incomplete'))


if __name__=='__main__':
    raise SystemExit(main())
