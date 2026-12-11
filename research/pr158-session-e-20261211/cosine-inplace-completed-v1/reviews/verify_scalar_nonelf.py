#!/usr/bin/env python3
"""Read-only archive verification; never imports or runs the archived harness."""
import argparse
import hashlib
import importlib.util
import json
from pathlib import Path
import statistics
import shlex
import sys
import zipfile
from verify_cluster_archive import EXPECTED_HARNESS, REFS, REQUIRED

sys.dont_write_bytecode = True
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('archive', type=Path)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--inspection', type=Path, required=True)
parser.add_argument('--artifact-id', type=int, required=True)
args = parser.parse_args()
assert not sys.flags.optimize
helper = Path(__file__).with_name('independent_base.py')
spec = importlib.util.spec_from_file_location('independent_base', helper)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
inspection = json.loads(args.inspection.read_text())
assert inspection['artifact_id'] == args.artifact_id == 16535493688
assert inspection['archive_sha256'] == 'e8e34a04c829e35c86ff931ab5785e277c948636961a6cd36e13e3a022b73d5c'
assert inspection['archive_bytes'] == 67401501
root=Path(__file__).resolve().parent.parent
derivation=json.loads((root/'manifests/derivation.json').read_text())
assert args.archive.resolve() == (root/derivation['derived_archive']['path']).resolve()
assert args.archive.stat().st_size == derivation['derived_archive']['bytes']
with args.archive.open('rb') as stream:
    assert hashlib.file_digest(stream,'sha256').hexdigest()==derivation['derived_archive']['sha256']
elf_receipts=derivation['omitted_elf_members']
excluded={row['name']:row for row in elf_receipts}
prior=json.loads((root/'reviews/scalar-independent-review.json').read_text())
assert elf_receipts==prior['elf_members_stream_rehashed']
assert len(excluded)==6
assert set(excluded)=={f'builds/{role}/{name}' for role in ('baseline','cosine')
                      for name in ('server','drivers/native-driver','drivers/service-driver')}
for name,record in excluded.items():
    assert {k:v for k,v in record.items() if k!='name'}==inspection['members'][name]
z=zipfile.ZipFile(args.archive)
assert set(z.namelist())==set(inspection['members'])-set(excluded)
assert len(z.namelist())==1146 and len(inspection['members'])==1152
preserved_bytes=0
for info in z.infolist():
    with z.open(info) as stream:
        assert hashlib.file_digest(stream,'sha256').hexdigest()==inspection['members'][info.filename]['sha256']
    assert info.file_size==inspection['members'][info.filename]['bytes']
    preserved_bytes+=info.file_size
assert preserved_bytes==19180337


assert len(z.namelist()) == len(set(z.namelist()))
assert all(not p.startswith('/') and '..' not in p.split('/') for p in z.namelist())
m.BASE = zipfile.Path(z)
m.load = lambda p: json.loads(p.read_text())
def stream_digest(path):
    if path.at in excluded:
        return excluded[path.at]['sha256']  # Prior receipt only; no absent-body rehash.
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()
m.digest = stream_digest
result = m.load(m.BASE / 'result.json')
declaration = m.load(m.BASE / 'declaration.json')
m.PREFIX = str(Path(result['declaration']['path']).parent) + '/'
checked = []

def receipt(r):
    p = m.mapped(r['path'])
    assert stream_digest(p) == r['sha256'], p.at
    if 'bytes' in r:
        actual_size=excluded[p.at]['bytes'] if p.at in excluded else z.getinfo(p.at).file_size
        assert actual_size == r['bytes'], p.at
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
    elif kind == 'native' and row['case']['args'][0] == 'update':
        n = row['case']['args'][1]
        assert events[2:] == [dict(event='done', verified=True, operations=count, all_source_rows_verified=n)]
        assert all(measured[key] == count for key in ('source_writes', 'refreshes', 'verified_source_rows', 'queries'))
    else:
        assert kind=='native' and len(events)==2
    if kind == 'native' and row['case']['args'][0] != 'kv':
        mode, n, dim, k, source = row['case']['args']
        for event in (row['ready'], measured):
            configuration = event['configuration']
            assert all(configuration[key] == value for key,value in dict(workload=mode,n=n,dim=dim,k=k,source=source).items())
            assert configuration['duration_ms'] == int(row['command'][-1])
    if kind == 'native' and row['case']['args'][0] != 'update':
        current = {key:row['ready'].get(key) for key in ('query_digest','response_digests','response_counts')}
        native_identities.setdefault(row['case']['label'], current)
        assert native_identities[row['case']['label']] == current
        if 'response_digests' in row['ready']:
            assert measured['response_digests'] == row['ready']['response_digests']
    assert m.mapped(row['stderr_path']).read_bytes()==b''
    return dict(ordinal=row['ordinal'],repetition=row['repetition'],case=row['case']['label'],role=row['role'],
                operations=count,elapsed_ns=measured['elapsed_ns'],p99_at_least_10000_operations=count>=10000,
                cpu_scope=row['cpu_scope'],metrics=metrics)

m.observation=observation
native_identities = {}
expected_refs = REFS
assert result['status'] in ('completed', 'failed') and result['independent_failures'] == []
if result['status'] == 'completed':
    assert result['performance_acceptance'] is None
assert set(declaration['refs']) == set(expected_refs)
assert len(declaration['case_order']) == len(set(declaration['case_order'])) == 22
assert set(declaration['case_order']) == set(declaration['cases'])
expected_labels=[f'cosine-{source}-d{dimension}-{surface}' for dimension in (16,256)
                 for source in ('hash','json') for surface in ('native','embedded','tcp')]
expected_labels += ['cosine-singleton-native','cosine-empty-native','control-l2-native',
                    'control-ip-native','control-update-native','plain-kv-native',
                    'plain-kv-embedded','plain-kv-tcp','cosine-zero-singleton-native','cosine-zero-many-native']
assert declaration['case_order'] == expected_labels
assert declaration['profile'] == dict(opt_level=3,lto='off',debug=0,codegen_units=128,jobs=2)
assert declaration['core_features_exact'] == ['fixed-clock','json','key-watch','persistence','probabilistic','search','timeseries','vector']
assert declaration['server_features_exact'] == ['default','probabilistic','sentinel','timeseries','vector']
assert declaration['aa']['pairs'] == declaration['ab']['pairs'] == 4
assert declaration['aa']['milliseconds'] == declaration['ab']['milliseconds'] == 5000
assert declaration['aa']['bounds'] == dict(ops_per_second=[0.95,1.05],cpu_ns_per_op=[0.95,1.05],p99_ns=[0.85,1.15])
assert declaration['aa']['additional_tcp_combined_cpu_bounds'] == [0.95,1.05]
assert declaration['p99_sample_floor'] == 10000
receipt(result['declaration'])
for r in m.load(m.BASE/'harness-manifest.json'): receipt(r)
for name, digest in EXPECTED_HARNESS.items():
    if name in ('cosine_cluster_perf.py', 'cosine_cluster_perf_checks.py'):
        continue
    assert inspection['members']['harness/' + name]['sha256'] == digest, name
assert inspection['members']['harness/native_driver.rs']['sha256'] == EXPECTED_HARNESS['cosine_native_driver.rs']
pins=m.load(m.BASE/'harness/frozen-helper-receipts.json')['files']
assert len(pins) == 16
for pin in pins:
    member=inspection['members']['harness/'+pin['destination']]
    assert member['sha256'] == pin['sha256'] and member['bytes'] == pin['bytes']
assert declaration['refs']['cosine']['expected_parent'] == expected_refs['baseline'][0]
gate=m.load(m.BASE/'semantic-gate-used.json')['result']
assert gate['passed'] and (gate['commit'],gate['tree']) == expected_refs['cosine']
assert gate['core_features'] == declaration['core_features_exact'] and gate['profile'] == declaration['profile']
assert gate['test_mode'] is True and gate['required_tests_ok'] == REQUIRED
assert 'release: 1.100.0' in result['toolchain']['rustc'].splitlines()
assert 'host: x86_64-unknown-linux-gnu' in result['toolchain']['rustc'].splitlines()
builds={}
for name, ref in declaration['refs'].items():
    assert (ref['commit'],ref['tree']) == expected_refs[name]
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
    receipt(manifest['server'])
    assert drivers['selected_drivers'] == ['native','service']
    assert drivers['artifacts_sha256'] == manifest['cargo_json']['sha256']
    assert drivers['profile'] == dict(opt_level=3,lto='off',codegen_units=128,debug=0)
    for kind,item in drivers['drivers'].items():
        assert m.digest(m.BASE/'harness'/(kind+'_driver.rs'))==item['source_sha256']
        assert m.digest(m.mapped(item['path'])) == item['artifact_sha256']
        words, = [words for words in drivers['commands'] if words[-1] == item['path']]
        assert words[0] == result['toolchain']['rustc_executable']['path']
        for flag in ('opt-level=3','lto=off','codegen-units=128','debuginfo=0'):
            assert any(words[i]=='-C' and words[i+1]==flag for i in range(len(words)-1))
        for library in ('nazo_state',) + (('nazo_state_server',) if kind=='service' else ()):
            assert library+'='+drivers['libraries'][library]['path'] in words
    actual=m.load(m.mapped(result['actual_product_profiles'][name]['path']))
    receipt(result['actual_product_profiles'][name])
    assert actual['passed'] and actual['profile']==declaration['profile'] and actual['test_mode'] is False
    assert actual['frozen_build_manifest']==result['builds'][name]
    receipt(actual['cargo_stderr'])
    stderr=(m.BASE/'builds'/name/'cargo.stderr').read_text()
    commands=[shlex.split(line.split('Running `',1)[1].rsplit('`',1)[0]) for line in stderr.splitlines()
              if 'Running `' in line and ('--crate-name nazo_state ' in line or '--crate-name nazo_state_server ' in line)]
    assert len(commands)==3
    for target,kind,closure in [('nazo_state','lib',manifest['core_features']),('nazo_state_server','lib',manifest['server_features']),('nazo-state-server','bin',manifest['server_features'])]:
        artifact,=[a for a in cargo if a.get('reason')=='compiler-artifact' and a['target']['name']==target and a['target']['kind']==[kind]]
        assert artifact['features']==closure
        assert artifact['profile']==dict(opt_level='3',debuginfo=0,debug_assertions=False,overflow_checks=False,test=False)
        words,=[words for words in commands if words[words.index('--crate-name')+1]==target.replace('-','_') and words[words.index('--crate-type')+1]==kind]
        assert result['toolchain']['rustc_executable']['path'] in words and '--test' not in words
        assert '--target' not in words or words[words.index('--target')+1] == 'x86_64-unknown-linux-gnu'
        codegen={}
        for i,word in enumerate(words[:-1]):
            if word=='-C':
                key,_,value=words[i+1].partition('=')
                codegen.setdefault(key,[]).append(value)
        assert codegen['opt-level']==['3'] and codegen['lto']==['off'] and codegen['codegen-units']==['128']
        assert codegen.get('debuginfo',[]) in ([],['0'])
        assert sorted(words[i+1][9:-1] for i,word in enumerate(words[:-1]) if word=='--cfg' and words[i+1].startswith('feature="'))==closure
    builds[name]=dict(ref=ref,profile=manifest['profile'],core_features=manifest['core_features'],server_features=manifest['server_features'],
                      worktree=manifest['worktree'],server=manifest['server'],drivers=drivers['drivers'])
assert len({b['worktree'] for b in builds.values()})==1
candidate,=set(builds)-{'baseline'}
reports,counts,summary_matches={}, {}, 0
cluster_report = None
expected_stages=['baseline-preflight','cosine-preflight','cosine-three-primary','cosine-aa','cosine-ab']
assert len(result['stages']) in (4,5), 'Interrupted or incomplete study requires raw-failure attribution'
assert [stage['name'] for stage in result['stages']] == expected_stages[:len(result['stages'])]
for stage in result['stages']:
    assert stage['complete']
    name=stage['name']
    if stage.get('finite_correctness_only'):
        receipt(stage['result'])
        cluster=m.load(m.mapped(stage['result']['path']))
        assert stage['passed'] and cluster['passed'] and cluster['complete']
        assert cluster['actual_observations']==cluster['planned_observations']==64
        assert len(cluster['runs'])==4 and len(cluster['comparisons'])==4
        assert all(row['equivalent'] for row in cluster['comparisons'])
        cluster_report=dict(runs=len(cluster['runs']),observations=64,performance=False)
        for run in cluster['runs']:
            source='cosine' if run['role']=='candidate' else 'baseline'
            assert run['complete'] and run['binary']['sha256']==builds[source]['server']['sha256']
            assert len(run['nodes'])==3 and all(node['running_elf']['sha256']==run['binary']['sha256'] and 'exit_code' in node and not node['exited_before_cleanup'] for node in run['nodes'])
            assert len(run['samples'])==16 and {s['source'] for s in run['samples']}=={'hash','json'}
            for sample in run['samples']:
                assert sample['verified'] and sample['decoded']==sample['oracle']['response']
        continue
    for key in ('identity','runs','config'):receipt(stage[key])
    identity=m.load(m.BASE/'runs'/name/'identity.json')
    config=m.load(m.BASE/'configs'/(name+'.json'))
    if stage['functional_only']:
        assert name in ('baseline-preflight','cosine-preflight')
        assert list(config['roles']) == ['same_binary_a','same_binary_b']
        assert stage['repetitions'] == 1 and stage['milliseconds'] == 1 and stage['aa_gate'] is False
    else:
        assert list(config['roles']) == (['baseline_a','baseline_b'] if name=='cosine-aa' else ['baseline','candidate'])
        assert stage['repetitions'] == 4 and stage['milliseconds'] == 5000
        assert stage['aa_gate'] == (name=='cosine-aa')
    assert identity['config']==config and identity['config_sha256']==m.digest(m.BASE/'configs'/(name+'.json'))
    assert identity['script_sha256']==m.digest(m.BASE/'harness'/'run.py')
    for path,digest in identity['plans'].items():assert m.digest(m.mapped(path))==digest
    for role,items in identity['binaries'].items():
        source=candidate if role=='candidate' or name==candidate+'-preflight' else 'baseline'
        build=builds[source]
        assert items['server']['sha256']==build['server']['sha256']
        for kind,item in items.items():
            if kind!='server':assert item['sha256']==build['drivers'][kind]['artifact_sha256']
    assert [case['label'] for case in config['cases']] == declaration['case_order']
    assert identity['repetitions']==stage['repetitions'] and identity['milliseconds']==stage['milliseconds']
    for case in config['cases']:
        assert {key:value for key,value in case.items() if key!='plan'} == declaration['cases'][case['label']]
    rows=[json.loads(line) for line in (m.BASE/'runs'/name/'runs.jsonl').read_text().splitlines()]
    assert len(rows)==len(config['cases'])*stage['repetitions']*2
    assert [(r['case']['label'],r['role'],r['repetition']) for r in rows]==[(r['case']['label'],r['role'],r['repetition']) for r in identity['schedule']]
    counts[name]=len(rows)
    if stage['functional_only']:
        for row in rows:observation(row,identity['clock_ticks'])
        continue
    assert [(row['case']['label'],row['role'],row['repetition']) for row in rows] == [
        (label,role,repetition) for repetition in range(stage['repetitions'])
        for offset,label in enumerate(declaration['case_order'])
        for role in (tuple(config['roles']) if (repetition+offset)%2==0 else tuple(reversed(config['roles'])))]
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
        is_tcp=next(item for item in config['cases'] if item['label']==case['label']).get('surface')=='tcp'
        expected_gates=set(declaration['aa']['bounds']) if name=='cosine-aa' else set()
        if name=='cosine-aa' and is_tcp:expected_gates.add('combined_cpu_ns_per_op')
        assert set(case['gates']) == expected_gates
        for metric,gate in case['gates'].items():
            expected_bounds=(declaration['aa']['additional_tcp_combined_cpu_bounds']
                             if metric=='combined_cpu_ns_per_op' else declaration['aa']['bounds'][metric])
            assert gate['inclusive_bounds'] == expected_bounds
        for metric,value in case['median_ratios'].items():assert m.close(own['median_ratios'][metric],value)
        combined=case['combined_cpu']
        assert m.close(own['median_ratios']['total_cpu_ns_per_op'],combined['median_ratio'])
        for pair,saved in zip(own['pairs'],combined['pairs']):
            assert pair['repetition']==saved['repetition']
            assert m.close(pair['ratios']['total_cpu_ns_per_op'],saved['ratio'])
            for role,side in zip(config['roles'],('first','second')):
                metrics=pair[side]['metrics']
                component=saved['components'][role]
                assert m.close(component['primary_cpu_ns_per_op'],metrics['cpu_ns_per_op'])
                assert m.close(component['client_cpu_ns_per_op'],metrics.get('client_cpu_ns_per_op',0))
                assert m.close(component['total_cpu_ns_per_op'],metrics['total_cpu_ns_per_op'])
        if 'combined_cpu_ns_per_op' in case['gates']:
            lower,upper=declaration['aa']['additional_tcp_combined_cpu_bounds']
            own['aa_gates']['combined_cpu_ns_per_op']=lower<=own['median_ratios']['total_cpu_ns_per_op']<=upper
        for metric,gate in case['gates'].items():
            assert own['aa_gates'][metric]==gate['passed']
            source_metric='total_cpu_ns_per_op' if metric=='combined_cpu_ns_per_op' else metric
            assert m.close(own['median_ratios'][source_metric],gate['median_ratio'])
        assert case['passed']==all(own['aa_gates'].values())
        assert case['p99_sample_floor']==10000
        assert case['p99_sample_counts']=={role:[pair[side]['operations'] for pair in own['pairs']] for role,side in zip(config['roles'],('first','second'))}
        for pair,saved in zip(own['pairs'],case['pairs']):
            assert pair['repetition']==saved['repetition'] and pair['order']==saved['order']
            assert all(m.close(pair['ratios'][key],value) for key,value in saved['ratios'].items())
        if 'p99_sample_floor_met' in case:assert case['p99_sample_floor_met']==own['every_sample_at_least_10000_operations']
        if 'p99_sampling' in case:assert case['p99_sampling']['all_runs_meet_minimum']==own['every_sample_at_least_10000_operations']
        if 'ready_memory_comparison' in case:
            for source,target in (('ready_rss_kib','rss_kib'),('ready_pss_kib','pss_kib')):
                assert m.close(own['median_ratios'][source],case['ready_memory_comparison']['median_ratios'][target])
        own['throughput_improved_pairs']=sum(p['ratios']['ops_per_second']>1 for p in own['pairs'])
        own['cpu_improved_pairs']=sum(p['ratios']['cpu_ns_per_op']<1 for p in own['pairs'])
        summary_matches+=1
    assert stored['passed'] == all(case['passed'] for case in stored['cases'])
    reports[name]=report
expected_counts={'baseline-preflight':44,'cosine-preflight':44,'cosine-aa':176}
aa_passed=all(all(case['aa_gates'].values()) for case in reports['cosine-aa']['cases'].values())
if aa_passed:
    expected_counts['cosine-ab']=176
    assert 'cosine-ab' in reports and result['status']=='completed'
else:
    assert 'cosine-ab' not in reports and result['status']=='failed'
    assert 'A/A validity gate failed: cosine-aa' in result['failure']['message']
    assert not any(name.startswith(('runs/cosine-ab/', 'configs/cosine-ab.json')) for name in z.namelist())
assert counts == expected_counts
output=dict(run=48802012398,job=150044787176,artifact=inspection['artifact_id'],cluster_correctness=cluster_report,elf_members_stream_rehashed=[],excluded_elf_prior_receipts_bound=elf_receipts,archive_scope='Derived non-ELF ZIP; original ZIP container and six ELF bodies absent',original_zip_sha256=inspection['archive_sha256'],archive=str(args.archive),zip_sha256=hashlib.file_digest(args.archive.open('rb'),'sha256').hexdigest(),
            reviewer_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),helper_sha256=hashlib.sha256(helper.read_bytes()).hexdigest(),
            original_status=result['status'],original_failure=result.get('failure'),
            checks='All retained non-ELF members and six prior excluded-ELF receipts, source snapshots, actual product rustc flags/Cargo features/profile, driver flags/hashes, binary and running identity, every raw histogram/tick/stdout/schedule/duration, update completion, combined CPU, untrimmed paired medians and gates; no archived harness executed.',
            binary_limit='Six excluded ELF identities are bound to prior full-stream receipts; zero excluded ELF bodies were rehashed offline. Running cluster process receipts agree with those identities.',
            stage_runs=counts,total_runs=sum(counts.values()),summary_cases_checked=summary_matches,
            builds=builds,checked_receipts=checked,panels=reports)
args.output.write_text(json.dumps(output,indent=2)+'\n')
compact=dict(archive=args.archive.name,original_status=result['status'],runs=counts,total=sum(counts.values()),summary_cases_checked=summary_matches,
             panels={s:{c:{'ratio':v['median_ratios'],'gates':v['aa_gates'],'operations':v['operations_range'],
                           'positive_pairs':v['throughput_improved_pairs'],'floor_10000':v['every_sample_at_least_10000_operations']}
                        for c,v in p['cases'].items()} for s,p in reports.items()})
print(json.dumps(compact,indent=2))
