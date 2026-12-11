#!/usr/bin/env python3
"""Read-only archive verification; never imports or runs the archived harness."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import statistics
import sys
import zipfile

sys.dont_write_bytecode = True
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('archive', type=Path)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--member-manifest', type=Path,
                    help='Verify preserved members for artifact ID instead of a physical ZIP')
args = parser.parse_args()
assert not sys.flags.optimize
helper = Path(__file__).with_name('independent_base.py')
spec = importlib.util.spec_from_file_location('independent_base', helper)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
if args.member_manifest:
    from archive_adapter import open_artifact
    z = open_artifact(args.member_manifest, str(args.archive))
    member_root = z.root()
    original_container_receipt = z.artifact['original_zip']
else:
    z = zipfile.ZipFile(args.archive)
    member_root = zipfile.Path(z)
    original_container_receipt = None
assert len(z.namelist()) == len(set(z.namelist()))
assert all(not p.startswith('/') and '..' not in p.split('/') for p in z.namelist())
m.BASE = member_root
m.load = lambda p: json.loads(p.read_text())
m.digest = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
result = m.load(m.BASE / 'result.json')
declaration = m.load(m.BASE / 'declaration.json')
m.PREFIX = str(Path(result['declaration']['path']).parent) + '/'
checked = []

def receipt(r):
    p = m.mapped(r['path'])
    data = p.read_bytes()
    assert hashlib.sha256(data).hexdigest() == r['sha256'], p.at
    if 'bytes' in r:
        assert len(data) == r['bytes'], p.at
    checked.append(p.at)

def observation(row, ticks):
    assert row['verified'] and row['returncode'] == 0
    measured = row['measured']
    assert measured.get('all_replies_verified', measured.get('verified')) is True
    count, lo, hi = m.p99(measured)
    assert count > 0 and measured['elapsed_ns'] > 0
    a, b = row['before'], row['after']
    assert a['starttime_ticks'] == b['starttime_ticks']
    assert a['stat_read_before_ns'] <= a['stat_read_after_ns'] < b['stat_read_before_ns'] <= b['stat_read_after_ns']
    tick = 10**9 / ticks
    cpu_ticks = b['cpu_ticks'] - a['cpu_ticks']
    assert cpu_ticks >= 0
    metrics = dict(ops_per_second=count*10**9/measured['elapsed_ns'],
                   cpu_ns_per_op=cpu_ticks*tick/count, p99_ns=hi, p99_ns_lower=lo,
                   rss_kib=b['VmRSS'], pss_kib=b['Pss'],
                   ready_rss_kib=a['VmRSS'], ready_pss_kib=a['Pss'],
                   cpu_two_tick_bound_ns_per_op=2*tick/count)
    for key in ('ops_per_second','cpu_ns_per_op','p99_ns','p99_ns_lower','rss_kib','pss_kib'):
        assert m.close(metrics[key], row[key]), (row['ordinal'],key)
    assert cpu_ticks == row['cpu_delta_ticks'] and tick == row['cpu_tick_ns']
    metrics.update(total_cpu_ns_per_op=metrics['cpu_ns_per_op'], total_rss_kib=metrics['rss_kib'], total_pss_kib=metrics['pss_kib'])
    if row['driver_before'] is not None:
        x, y = row['driver_before'], row['driver_after']
        assert x['starttime_ticks'] == y['starttime_ticks']
        client = (y['cpu_ticks']-x['cpu_ticks'])*tick/count
        assert m.close(client,row['client_cpu_ns_per_op'])
        metrics['client_cpu_ns_per_op']=client
        metrics['total_cpu_ns_per_op']+=client
        metrics['total_rss_kib']+=y['VmRSS']
        metrics['total_pss_kib']+=y['Pss']
    events=[json.loads(line) for line in m.mapped(row['stdout_path']).read_text().splitlines()]
    assert events[:2] == [row['ready'],measured]
    kind=row['case']['kind']
    if kind in ('service','json'):
        assert events[2:] == [{'event':'done','verified':True}]
    elif kind=='field':
        done=row['field_completion']
        assert events[2:] == [done]
        assert done['verified'] and done['all_replies_verified'] and done['full_field_document_matrix_verified']
        assert done['operations']==count
        assert done['final_model_digest']==measured['measured_model_digest']
        mode,n,dim,fields,source=row['case']['args']
        expected=dict(mode=mode,n=n,dim=dim,vector_fields=fields,source=source,precision='FLOAT64',algorithm='FLAT')
        for event in (row['ready'],measured):
            assert all(event['configuration'][key]==value for key,value in expected.items())
        assert row['ready']['preflight']['full_field_document_matrix_verified'] is True
        assert measured['rotation']['complete_field_rounds']==count//max(1,fields)
        assert measured['rotation']['vector_fields_queried']==(min(count,fields) if fields else 0)
        policy=measured['p99_interpretation']
        assert policy['minimum_operations_for_study_comparison']==10000
        assert policy['meets_operation_threshold']==(count>=10000)
    else:
        assert kind=='native' and len(events)==2
    assert m.mapped(row['stderr_path']).read_bytes()==b''
    return dict(ordinal=row['ordinal'],repetition=row['repetition'],case=row['case']['label'],role=row['role'],
                operations=count,elapsed_ns=measured['elapsed_ns'],p99_at_least_10000_operations=count>=10000,
                cpu_scope=row['cpu_scope'],metrics=metrics)

m.observation=observation
receipt(result['declaration'])
for r in m.load(m.BASE/'harness-manifest.json').values(): receipt(r)
builds={}
for name, ref in declaration['refs'].items():
    manifest=m.load(m.BASE/'builds'/name/'manifest.json')
    drivers=m.load(m.BASE/'builds'/name/'drivers'/'manifest.json')
    assert manifest['complete'] and manifest['sources_unchanged'] and manifest['ref']==ref
    for key in ('source_before','source_after','driver_manifest','cargo_json'):receipt(manifest[key])
    receipt(result['builds'][name])
    before=m.load(m.BASE/'builds'/name/'source-before.json')
    after=m.load(m.BASE/'builds'/name/'source-after.json')
    assert before['tracked_files']==after['tracked_files'] and not before['dirty_status'] and not after['dirty_status']
    assert before['head']==after['head']==ref['commit'] and before['tree']==after['tree']==ref['tree']
    assert manifest['profile']==declaration['profile']
    assert manifest['core_features']==declaration['core_features_exact']
    assert manifest['server_features']==declaration['server_features_exact']
    cargo=[json.loads(line) for line in (m.BASE/'builds'/name/'cargo.jsonl').read_text().splitlines() if line.startswith('{')]
    assert [r for r in cargo if r.get('reason')=='build-finished']==[{'reason':'build-finished','success':True}]
    for crate,features in (('nazo_state',manifest['core_features']),('nazo_state_server',manifest['server_features'])):
        records=[r for r in cargo if r.get('reason')=='compiler-artifact' and r['target']['name']==crate and r['target']['kind']==['lib']]
        assert len(records)==1 and records[0]['features']==features
        assert records[0]['profile']==dict(opt_level='3',debuginfo=0,debug_assertions=False,overflow_checks=False,test=False)
    for kind,item in drivers['drivers'].items():
        assert m.digest(m.BASE/'harness'/(kind+'_driver.rs'))==item['source_sha256']
    builds[name]=dict(ref=ref,profile=manifest['profile'],core_features=manifest['core_features'],server_features=manifest['server_features'],
                      worktree=manifest['worktree'],server=manifest['server'],drivers=drivers['drivers'])
assert len({b['worktree'] for b in builds.values()})==1
candidate,=set(builds)-{'baseline'}
reports,counts,summary_matches={}, {}, 0
for stage in result['stages']:
    assert stage['complete']
    name=stage['name']
    for key in ('identity','runs','config'):receipt(stage[key])
    identity=m.load(m.BASE/'runs'/name/'identity.json')
    config=m.load(m.BASE/'configs'/(name+'.json'))
    assert identity['config']==config and identity['config_sha256']==m.digest(m.BASE/'configs'/(name+'.json'))
    assert identity['script_sha256']==m.digest(m.BASE/'harness'/'run.py')
    for path,digest in identity['plans'].items():assert m.digest(m.mapped(path))==digest
    for role,items in identity['binaries'].items():
        source=candidate if role=='candidate' or name==candidate+'-preflight' else 'baseline'
        build=builds[source]
        assert items['server']['sha256']==build['server']['sha256']
        for kind,item in items.items():
            if kind!='server':assert item['sha256']==build['drivers'][kind]['artifact_sha256']
    rows=[json.loads(line) for line in (m.BASE/'runs'/name/'runs.jsonl').read_text().splitlines()]
    assert len(rows)==len(config['cases'])*stage['repetitions']*2
    assert [(r['case']['label'],r['role'],r['repetition']) for r in rows]==[(r['case']['label'],r['role'],r['repetition']) for r in identity['schedule']]
    counts[name]=len(rows)
    if stage['functional_only']:
        for row in rows:observation(row,identity['clock_ticks'])
        continue
    for row in rows:assert row['measured']['elapsed_ns']>=stage['milliseconds']*10**6
    shim=dict(panels={'knn':[c['label'] for c in config['cases']]},aa=declaration['aa'])
    report=m.panel(name,tuple(config['roles']),stage['repetitions'],shim)
    for label in report['cases']:
        fieldrows=[r for r in rows if r['case']['label']==label and r['case']['kind']=='field']
        if fieldrows:
            assert len({(r['ready']['ready_model_digest'],r['ready']['preflight']['initial_query_digest']) for r in fieldrows})==1
    stored=m.load(m.BASE/'runs'/name/'paired-summary.json')
    receipt(stage['paired_summary'])
    assert len(stored['cases'])==len(report['cases'])
    for case in stored['cases']:
        own=report['cases'][case['label']]
        for metric,value in case['median_ratios'].items():assert m.close(own['median_ratios'][metric],value)
        for metric,gate in case['gates'].items():assert own['aa_gates'][metric]==gate['passed']
        if 'p99_sample_floor_met' in case:assert case['p99_sample_floor_met']==own['every_sample_at_least_10000_operations']
        if 'p99_sampling' in case:assert case['p99_sampling']['all_runs_meet_minimum']==own['every_sample_at_least_10000_operations']
        if 'ready_memory_comparison' in case:
            for source,target in (('ready_rss_kib','rss_kib'),('ready_pss_kib','pss_kib')):
                assert m.close(own['median_ratios'][source],case['ready_memory_comparison']['median_ratios'][target])
        own['throughput_improved_pairs']=sum(p['ratios']['ops_per_second']>1 for p in own['pairs'])
        own['cpu_improved_pairs']=sum(p['ratios']['cpu_ns_per_op']<1 for p in own['pairs'])
        summary_matches+=1
    reports[name]=report
output=dict(archive=str(args.archive),zip_sha256=None if args.member_manifest else hashlib.file_digest(args.archive.open('rb'),'sha256').hexdigest(),
            original_container_receipt=original_container_receipt,
            container_limit='CAS mode verifies every preserved member; the original ZIP container is not reconstructed or newly rehashed.' if args.member_manifest else None,
            reviewer_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),helper_sha256=hashlib.sha256(helper.read_bytes()).hexdigest(),
            original_status=result['status'],original_failure=result.get('failure'),
            checks='All byte receipts, before/after source, actual Cargo features/profile, driver hashes, binary receipt agreement, every raw histogram/tick/stdout/schedule/duration, field model/rotation, paired medians and gates; no archived harness executed.',
            binary_limit='ELF files are absent from archive; this checks recorded identities rather than rehashing binaries.',
            stage_runs=counts,total_runs=sum(counts.values()),summary_cases_checked=summary_matches,
            builds=builds,checked_receipts=checked,panels=reports)
args.output.write_text(json.dumps(output,indent=2)+'\n')
compact=dict(archive=args.archive.name,original_status=result['status'],runs=counts,total=sum(counts.values()),summary_cases_checked=summary_matches,
             panels={s:{c:{'ratio':v['median_ratios'],'gates':v['aa_gates'],'operations':v['operations_range'],
                           'positive_pairs':v['throughput_improved_pairs'],'floor_10000':v['every_sample_at_least_10000_operations']}
                        for c,v in p['cases'].items()} for s,p in reports.items()})
print(json.dumps(compact,indent=2))
