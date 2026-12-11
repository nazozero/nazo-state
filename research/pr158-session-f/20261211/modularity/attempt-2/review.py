#!/usr/bin/env python3
"""Read-only independent audit of F modularity attempt 2; never executes binaries."""
from collections import Counter, defaultdict
from pathlib import Path
import hashlib
import itertools
import json
import math
import random
import statistics
import subprocess
import sys
import zipfile

ZIP = Path(sys.argv[1]) if len(sys.argv) > 1 else Path('/workspace/scratch/92c375efd11a/pr158-f-modularity-48788762120-2.zip')
OUT = Path(sys.argv[2]) if len(sys.argv) > 2 else Path('/workspace/scratch/92c375efd11a/modularity-audit/report.json')
REPO = Path(sys.argv[3]) if len(sys.argv) > 3 else Path('/workspace/scratch/7762e8fd4970/modularity-f')
BASE = 'b266f875110e982443b9a03512973e52739253b2'
STUDY = 'c952d6644c62ab1b317c27859aa894448fc99dc4'
EXPECTED_ZIP = '38986ab000f333c8a3356586519f66dededd1728ea920461b3d9a6c5aa12d31a'
checks = Counter()
errors = []

def check(value, section, explanation):
    checks[section] += 1
    if not value:
        errors.append({'section': section, 'explanation': explanation})

def close(a, b):
    return isinstance(a, (float, int)) and isinstance(b, (float, int)) and math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-12)

def sha(data):
    return hashlib.sha256(data).hexdigest()

def stream_sha(f):
    h = hashlib.sha256()
    total = 0
    while chunk := f.read(1048576):
        h.update(chunk)
        total += len(chunk)
    return h.hexdigest(), total

def hist(data):
    rows = [tuple(map(int, line.split())) for line in data.decode().splitlines() if line.strip()]
    check(len(rows) == len({n for n, _ in rows}), 'histograms', 'unique histogram bins')
    check(all(n >= 0 and c > 0 for n, c in rows), 'histograms', 'positive histogram counts')
    return Counter(dict(rows))

def quantile(h, percentile):
    rank = (sum(h.values()) * percentile + 99) // 100
    accumulated = 0
    for ns, count in sorted(h.items()):
        accumulated += count
        if accumulated >= rank:
            return ns / 1000
    raise ValueError('empty histogram')

def git_bytes(commit, path):
    return subprocess.check_output(['git', '-C', str(REPO), 'show', f'{commit}:{path}'])

with ZIP.open('rb') as f:
    archive_sha, archive_size = stream_sha(f)
check(archive_size == 33777879 and archive_sha == EXPECTED_ZIP, 'archive', 'exact downloaded GitHub artifact size and digest')
with zipfile.ZipFile(ZIP) as z:
    names = z.namelist()
    check(len(names) == len(set(names)), 'archive', 'unique ZIP member names')
    readj = lambda name: json.loads(z.read(name))
    inv = readj('file-hashes.json')['files']
    member_hashes = {}
    for info in z.infolist():
        with z.open(info) as f:
            digest, length = stream_sha(f)
        member_hashes[info.filename] = digest
        check(length == info.file_size, 'archive', f'CRC/read/size {info.filename}')
        if info.filename != 'file-hashes.json':
            check(info.filename in inv, 'inventory', f'member inventoried {info.filename}')
            check(inv.get(info.filename) == {'bytes': length, 'sha256': digest}, 'inventory', f'size/digest {info.filename}')
    omitted = sorted(set(inv) - set(names))
    check(all('/deps/' in path and path.startswith('builds/') and path.endswith(('.rlib', '.so')) for path in omitted), 'inventory', 'only declared dependency files omitted by uploader')

    inputs = readj('inputs.json')
    input_manifest = readj('inputs/input-manifest.json')
    for name, expected in inputs.items():
        check(member_hashes[f'inputs/{name}'] == expected, 'source', f'archived input {name}')
    for path, expected in input_manifest['files'].items():
        check(sha(git_bytes(STUDY, path)) == expected, 'source', f'published study input {path}')
        check(member_hashes['inputs/' + Path(path).name] == expected, 'source', f'archived input manifest {path}')
    check(sha(git_bytes(STUDY, 'tools/research/pr158_session_f_modularity_perf/input-manifest.json')) == inputs['input-manifest.json'], 'source', 'published input manifest itself')

    orchestration = readj('orchestration.json')
    check(orchestration['complete'] is True, 'orchestration', 'complete')
    check(orchestration['run']['id'] == '48788762120' and orchestration['run']['attempt'] == '2' and orchestration['run']['sha'] == STUDY, 'orchestration', 'exact run and attempt')
    check(orchestration['base'] == BASE, 'orchestration', 'frozen product source')
    for step in orchestration['steps']:
        check(step['complete'] is True and step['exit_code'] == 0, 'orchestration', step['label'] + ' completed exit 0')
        for stream in ['stdout', 'stderr']:
            prefix = '/pr158-f-modularity-results/'
            member = step[stream].split(prefix, 1)[1]
            check(member_hashes.get(member) == step[stream + '_sha256'], 'orchestration', step['label'] + ' ' + stream + ' raw digest')
    check(readj('static-checks.json')['tests_run'] == 30 and readj('static-checks.json')['successful'] is True, 'orchestration', '30 actual static preparation checks')
    source_comparison = readj('source-comparison.json')
    check(source_comparison['source_change'] is False and source_comparison['changed_paths'] == [], 'source', 'no product delta between capability arms')

    manifests = {arm: readj(f'builds/{arm}/manifest.json') for arm in ['full', 'reduced']}
    expected_core = ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'search', 'timeseries', 'vector']
    expected_service = ['probabilistic', 'timeseries', 'vector']
    core_by_arm = {'full': sorted(expected_core + ['replication']), 'reduced': expected_core}
    server_by_arm = {'full': sorted(expected_service + ['cluster', 'default', 'replication', 'sentinel']), 'reduced': expected_service}
    expected_profile = {'opt_level': '3', 'debuginfo': 0, 'debug_assertions': False, 'overflow_checks': False, 'test': False}
    raw_features = {}
    dependency_maps = {}
    actual_dependencies = {}
    for arm, m in manifests.items():
        check(m['head'] == BASE and m['source_status_clean'] and m['sources_unchanged'], 'builds', arm + ' exact clean product')
        check(m['source_diff_sha256'] == sha(b''), 'builds', arm + ' empty diff')
        check(m['exit_code'] == 0 and m['complete'] is True, 'builds', arm + ' actual successful build')
        check(m['server']['sha256'] == member_hashes[f'builds/{arm}/server'], 'builds', arm + ' actual included ELF bytes')
        check(m['cargo_messages_sha256'] == member_hashes[f'builds/{arm}/build.jsonl'], 'builds', arm + ' raw Cargo JSON digest')
        msgs = [json.loads(line) for line in z.read(f'builds/{arm}/build.jsonl').splitlines()]
        artifacts = [item for item in msgs if item.get('reason') == 'compiler-artifact']
        selected = [a for a in artifacts if a['target']['name'] in ['nazo_state', 'nazo_state_server', 'nazo-state-server']]
        check(selected == m['artifacts'], 'builds', arm + ' selected metadata equals raw Cargo messages')
        check(any(x.get('reason') == 'build-finished' and x.get('success') is True for x in msgs), 'builds', arm + ' actual build-finished true')
        check(len(selected) == 3, 'builds', arm + ' three exact production artifacts')
        raw_features[arm] = {}
        for a in selected:
            target = a['target']['name']
            expected = core_by_arm[arm] if target == 'nazo_state' else server_by_arm[arm]
            check(a['features'] == expected, 'builds', arm + ' raw features ' + target)
            check(a['profile'] == expected_profile and a['target']['edition'] == '2024', 'builds', arm + ' raw release profile ' + target)
            raw_features[arm][target] = a['features']
        env = m['environment']
        for key, value in {'CARGO_PROFILE_RELEASE_OPT_LEVEL':'3', 'CARGO_PROFILE_RELEASE_LTO':'off', 'CARGO_PROFILE_RELEASE_DEBUG':'0', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS':'128', 'CARGO_INCREMENTAL':'0', 'CARGO_BUILD_JOBS':'2'}.items():
            check(env[key] == value, 'builds', arm + ' requested env ' + key)
        check(not any(key in env for key in ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER']), 'builds', arm + ' no recorded flags or wrapper override')
        check('--offline' in m['command'] and '--locked' in m['command'] and '--release' in m['command'], 'builds', arm + ' offline locked release')
        if arm == 'reduced':
            check(m['command'][-3:] == ['--no-default-features','--features','vector,timeseries,probabilistic'], 'builds', 'exact reduced features CLI')
        else:
            check('--no-default-features' not in m['command'] and '--features' not in m['command'], 'builds', 'full default features CLI')
        first_party = {a['package_id'] for a in selected}
        dep_meta = sorted([{'package_id':a['package_id'], 'target':a['target']['name'], 'kind':a['target']['kind'], 'features':sorted(a['features']), 'profile':a['profile']} for a in artifacts if a['package_id'] not in first_party], key=lambda a:json.dumps(a,sort_keys=True))
        check(dep_meta == m['dependency_artifacts'], 'builds', arm + ' all dependency metadata matches original Cargo JSON')
        actual_dependencies[arm] = dep_meta
        outputs = {Path(m[role]['path']).name for role in ['core_rlib','service_rlib']}
        dependency_maps[arm] = {k:v for k,v in m['frozen_dependencies'].items() if k not in outputs}
        for name, digest in m['frozen_dependencies'].items():
            check(inv[f'builds/{arm}/deps/{name}']['sha256'] == digest, 'builds', arm + ' dependency inventory receipt ' + name)
        receipt_role = 'baseline' if arm == 'full' else 'candidate'
        check(readj(f'measurement/receipts/{receipt_role}.json') == m, 'builds', arm + ' measurement receipt exact')
    check(manifests['full']['source_sha256'] == manifests['reduced']['source_sha256'], 'source', 'identical source digest maps across arms')
    check(dependency_maps['full'] == dependency_maps['reduced'], 'builds', 'all non-core/server dependency byte receipts identical')
    check(actual_dependencies['full'] == actual_dependencies['reduced'], 'builds', 'all other dependency features/profiles match')
    for field in ['head_tree', 'repo', 'rustc', 'environment', 'boot_id', 'affinity']:
        check(manifests['full'][field] == manifests['reduced'][field], 'builds', 'same build field ' + field)
    source_map = manifests['full']['source_sha256']
    # Original sources are checked against Git objects; no checkout or build is run.
    git = subprocess.Popen(['git','-C',str(REPO),'cat-file','--batch'], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    for path, expected in source_map.items():
        git.stdin.write((BASE + ':' + path + '\n').encode()); git.stdin.flush()
        header = git.stdout.readline().decode().strip().split()
        if len(header) != 3 or header[1] != 'blob':
            raise RuntimeError('Missing source Git blob: ' + path)
        size = int(header[2]); data = git.stdout.read(size); git.stdout.read(1)
        check(sha(data) == expected, 'source', 'actual product Git bytes ' + path)
    git.stdin.close(); git.stdout.close(); check(git.wait() == 0, 'source', 'read-only Git blob stream complete')

    wire = readj('wire/receipt.json')
    check(wire['complete'] and wire['exit_code'] == 0 and wire['source_unchanged'], 'wire', 'wire build succeeded source unchanged')
    check(member_hashes['wire/wire-driver'] == wire['binary']['sha256'], 'wire', 'actual included wire ELF')
    wire_source = 'tools/redis_compat/pr158_performance/driver.rs'
    check(sha(git_bytes(BASE, wire_source)) == wire['source']['sha256'], 'wire', 'original driver Git bytes')
    check('--cfg' in wire['command'] and 'wire_only' in wire['command'] and '--edition=2024' in wire['command'], 'wire', 'wire-only std Rust edition2024')
    for flag in ['opt-level=3','lto=off','debuginfo=0','codegen-units=128']:
        check(flag in wire['command'], 'wire', 'direct rustc flag ' + flag)

    meta = readj('measurement/metadata.json')
    rows = [json.loads(line) for line in z.read('measurement/runs.jsonl').splitlines()]
    check(meta['complete'] is True and meta['completed_cells'] == 96 and len(rows) == 96, 'schedule', '96 complete actual cells')
    rng = random.Random(15820261211)
    expected_schedule = []
    for stage, arms in [('aa',[('A1','baseline'),('A2','baseline')]),('ab',[('A','baseline'),('B','candidate')])]:
        for block in range(6):
            cases = list(enumerate(itertools.product(['standalone'], ['get','mixed50'], [1,4])))
            rng.shuffle(cases)
            for ordinal, (surface,workload,clients) in cases:
                ordered = arms if (ordinal+block)%2 == 0 else list(reversed(arms))
                for position,(arm,binary_role) in enumerate(ordered):
                    name = f'{stage}-b{block:02d}-{surface}-{workload}-c{clients}-p{position}-{arm}'
                    expected_schedule.append(dict(stage=stage,block=block,arm=arm,binary_role=binary_role,surface=surface,workload=workload,clients=clients,position=position,name=name))
    check(meta['schedule'] == expected_schedule, 'schedule', 'exact seed, balance and case order regenerated independently')
    check([r['name'] for r in rows] == [r['name'] for r in expected_schedule], 'schedule', 'actual order equals frozen plan')
    check(len({r['name'] for r in rows}) == 96, 'schedule', 'no duplicate actual cells')
    check(len({r['owner_port'] for r in rows}) == 96, 'resources', 'unique reserved data ports')
    sample_records = []
    client_request_bytes = defaultdict(set)
    build_hashes = {'baseline':manifests['full']['server']['sha256'], 'candidate':manifests['reduced']['server']['sha256']}
    for row, planned in zip(rows, expected_schedule):
        name = row['name']; prefix = 'measurement/' + name + '/'
        check(readj(prefix+'result.json') == row, 'cells', name + ' result matches raw runs')
        check(all(row[k] == v for k,v in planned.items()), 'cells', name + ' labels match frozen schedule')
        check(row['binary_sha256'] == build_hashes[row['binary_role']], 'cells', name + ' exact arm ELF binding')
        check(row['pipeline'] == 16 and row['keys_per_client'] == 64 and row['value_bytes'] == 32 and row['mode'] == 'memory' and row['surface'] == 'standalone', 'cells', name + ' workload identity')
        check(row['final_state_verified'] is True and row['reportable'] is True, 'cells', name + ' actual driver oracle and budget')
        drivers = readj(prefix+'drivers.json'); events = readj(prefix+'driver-events.json'); samples = readj(prefix+'process-samples.json'); processes = readj(prefix+'processes.json')
        check(len(drivers) == row['clients'] and len(row['per_client']) == row['clients'], 'clients', name + ' client count')
        check(len(processes) == 1 and processes[0]['command'][1:] == ['127.0.0.1:'+str(row['owner_port']),'128'] and processes[0]['bus'] is None, 'resources', name + ' one standalone service with capacity128')
        check(processes[0]['command'][0].endswith('/builds/' + ('full' if row['binary_role']=='baseline' else 'reduced') + '/server'), 'resources', name + ' arm executable selection')
        check(processes[0]['cpus'] == [0], 'resources', name + ' server placement')
        pooled = Counter()
        for i,(driver,client) in enumerate(zip(drivers,row['per_client'])):
            check(driver['client'] == i and driver['command'][-4:] == ['tcp',str(row['owner_port']),row['workload'],'1000'], 'clients', name + f' client{i} exact command')
            expected_env = {'BATCH_LIMIT':'1000000','KEYS':'64','KEY_BYTES':'8','MAX_MS':'5000','MIN_BATCHES':str(math.ceil(1000/row['clients'])),'OWNER':f'{{f-bench}}:c{i}:','PIPELINE':'16','RESIDENT_KEYS':'64','VALUE_BYTES':'32'}
            check(all(driver['environment'].get(k)==v for k,v in expected_env.items()), 'clients', name + f' client{i} fixed env')
            check(driver['cpus'] == [[2],[3]][i%2], 'resources', name + f' client{i} affinity')
            check(z.read(prefix+f'client-{i}.stderr.log') == b'', 'clients', name + f' client{i} stderr empty')
            ev = [e for e in events if e['client']==i]
            check(len(ev)==3 and ev[0]['value']=={'phase':'ready'} and ev[1]['value']=={'phase':'measured'} and ev[2]['value']==client, 'barriers', name + f' client{i} phases exact')
            check(ev[0]['monotonic_ns'] <= samples['before'][0]['sample_begin_monotonic_ns'] and samples['release_end_monotonic_ns'] <= ev[1]['monotonic_ns'] <= samples['measured_barriers_observed_monotonic_ns'] and samples['after'][0]['sample_end_monotonic_ns'] <= ev[2]['monotonic_ns'], 'barriers', name + f' client{i} ready/CPU/measure/verification order')
            check(client['commands'] == 16*client['batches'] and client['final_state_verified'] is True and client['minimum_batches_met'] is True and client['debug_assertions'] is False and client['phase']==(4+client['batches']) % (8 if row['workload']=='get' else 16), 'clients', name + f' client{i} final oracle metadata')
            check(1 <= client['seconds'] < 5.1 and client['batches'] >= math.ceil(1000/row['clients']) and client['batches'] < 1000000, 'budget', name + f' client{i} duration and noncap')
            check(close(client['commands_per_second'], client['commands']/client['seconds']), 'arithmetic', name + f' client{i} throughput')
            client_request_bytes[row['workload']].add(client['request_bytes']/client['commands'])
            h = hist(z.read(prefix+f'client-{i}.hist')); pooled.update(h)
            check(sum(h.values()) == client['batches'], 'histograms', name + f' client{i} all batches represented')
            for percentile in [50,99]:
                check(close(quantile(h,percentile),client[f'p{percentile}_us']), 'arithmetic', name + f' client{i} P{percentile} from raw bins')
            sample_records.append({'stage':row['stage'],'case':row['workload']+f'-c{row["clients"]}','seconds':client['seconds'],'batches':client['batches']})
        check(pooled == hist(z.read(prefix+'pooled.hist')), 'histograms', name + ' pooled counts exact sum of clients')
        check(row['batches']==sum(c['batches'] for c in row['per_client']) and row['commands']==sum(c['commands'] for c in row['per_client']) and row['commands']==row['batches']*16, 'arithmetic', name + ' total command/batch counts')
        wall = (samples['measured_barriers_observed_monotonic_ns']-samples['release_begin_monotonic_ns'])/1e9
        elapsed = row['per_client'][0]['seconds'] if row['clients']==1 else wall
        check(close(row['seconds'],elapsed) and close(row['barrier_wall_seconds'],wall) and close(row['commands_per_second'],row['commands']/elapsed) and close(row['barrier_wall_commands_per_second'],row['commands']/wall), 'arithmetic', name + ' driver/barrier throughput')
        check(row['release_skew_ns']==samples['release_end_monotonic_ns']-samples['release_begin_monotonic_ns'], 'arithmetic', name + ' release skew')
        check(samples['before'][0]['sample_end_monotonic_ns'] <= samples['release_begin_monotonic_ns'] <= samples['release_end_monotonic_ns'] <= samples['measured_barriers_observed_monotonic_ns'] <= samples['after'][0]['sample_begin_monotonic_ns'], 'barriers', name + ' CPU barrier endpoints')
        first,last = samples['before'][0], samples['after'][0]
        delta = last['cpu_ns']-first['cpu_ns']; node = row['per_node'][0]
        check(first['pid']==last['pid']==processes[0]['pid']==node['pid'] and delta>=0, 'resources', name + ' same live process CPU clock')
        check(node['cpu_total_ns']==delta and close(node['cpu_ns_per_command'],delta/row['commands']) and close(row['cpu_ns_per_command'],delta/row['commands']) and close(row['owner_cpu_ns_per_command'],delta/row['commands']), 'arithmetic', name + ' server CPU per command')
        check(close(node['cpu_sample_window_seconds'],(last['sample_begin_monotonic_ns']-first['sample_begin_monotonic_ns'])/1e9), 'arithmetic', name + ' CPU sampling window')
        for metric in ['rss_kib','pss_kib']:
            check(row[metric]==row['owner_'+metric]==node[metric]==last[metric], 'arithmetic', name + ' measured endpoint ' + metric)
        check(node['lifetime_peak_rss_kib']==last['peak_rss_kib'], 'arithmetic', name + ' lifetime peak RSS marker')
        for percentile in [50,99]:
            check(close(row[f'p{percentile}_us'],quantile(pooled,percentile)), 'arithmetic', name + f' pooled P{percentile}')
        capacity = readj(prefix+'connection-capacity.json')
        check(capacity['complete'] and capacity['all_opened_connections_closed'] and capacity['expected_maxclients']==128 and capacity['simultaneous_connections_per_node']==5 and capacity['ping_rounds']==2, 'capacity', name + ' actual capacity fixture completed')
        conns=capacity['nodes'][0]['connections']; requests=capacity['nodes'][0]['requests']
        check(len(conns)==5 and all(c['opened'] and c['closed'] for c in conns), 'capacity', name + ' five connections owned/released')
        check(len(requests)==11 and requests[0]['reply']==['*',[['$','6d6178636c69656e7473'],['$','313238']]], 'capacity', name + ' maxclients128 original response')
        check(all(r['reply']==['+','PONG'] for r in requests[1:]) and {(r['round'],r['connection']) for r in requests[1:]}==set(itertools.product(range(2),range(5))), 'capacity', name + ' every held connection two PINGs')
        check(capacity['ended_utc'] <= min(e['observed_utc'] for e in events), 'capacity', name + ' capacity completes before driver measurement')
    check(all(len(v)==1 for v in client_request_bytes.values()), 'clients', 'identical measured request bytes per command within each workload')
    check(max(r['ended_utc'] for r in rows if r['stage']=='aa') <= meta['aa_gate']['checked_utc'] <= min(r['started_utc'] for r in rows if r['stage']=='ab'), 'schedule', 'all AA completed and gate recorded before any AB start')
    check(all(a['ended_utc'] <= b['started_utc'] for a,b in zip(rows,rows[1:])), 'schedule', 'serial actual measurement cells')

    bounds = {'commands_per_second':(0.95,1.05),'cpu_ns_per_command':(0.95,1.05),'p99_us':(0.85,1.15)}
    metrics = ['commands_per_second','cpu_ns_per_command','owner_cpu_ns_per_command','p99_us','rss_kib','pss_kib']
    summary=readj('measurement/summary.json'); recorded_gate=readj('measurement/aa-gate.json')
    aa=[]; ab=[]; bad_pairs=[]
    check(recorded_gate['passed'] is True and recorded_gate['errors']==[] and recorded_gate['pairs_per_case']==6, 'aa_gate', 'recorded AA gate succeeded')
    for stage in ['aa','ab']:
        for workload,clients in itertools.product(['get','mixed50'],[1,4]):
            expected_arms=['A1','A2'] if stage=='aa' else ['A','B']
            cell={(r['block'],r['arm']):r for r in rows if r['stage']==stage and r['workload']==workload and r['clients']==clients}
            check(len(cell)==12, 'comparisons', f'{stage}/{workload}/{clients} six complete pairs')
            recorded=[x for x in summary['comparisons'] if x['stage']==stage and x['workload']==workload and x['clients']==clients]
            check(len(recorded)==1, 'comparisons', f'{stage}/{workload}/{clients} exactly one recorded summary')
            report={'workload':workload,'clients':clients,'metrics':{}}
            for metric in metrics:
                pairs=[]
                for block in range(6):
                    left,right=[cell[(block,arm)] for arm in expected_arms]
                    a,b=left[metric],right[metric]; ratio=b/a
                    pairs.append({'block':block,'left':a,'right':b,'ratio':ratio,'percent_change':100*(ratio-1),'first_arm':left['arm'] if left['position']==0 else right['arm']})
                    original=recorded[0]['metrics'][metric]['pairs'][block]
                    check(original['block']==block and all(close(original[k],pairs[-1][k]) for k in ['left','right','ratio','percent_change']), 'comparisons', f'{stage}/{workload}/{clients}/{metric}/{block} raw pair')
                    if stage=='aa' and metric in bounds and not (bounds[metric][0] <= ratio <= bounds[metric][1]):
                        bad_pairs.append({'case':workload+f'-c{clients}','metric':metric,**pairs[-1]})
                ratios=[p['ratio'] for p in pairs]; changes=[p['percent_change'] for p in pairs]
                rec=recorded[0]['metrics'][metric]
                for key,value in {'median_percent_change':statistics.median(changes),'min_percent_change':min(changes),'max_percent_change':max(changes),'max_absolute_percent_change':max(map(abs,changes))}.items():
                    check(close(rec[key],value), 'comparisons', f'{stage}/{workload}/{clients}/{metric}/{key}')
                less=sum(x<1 for x in ratios); equal=sum(x==1 for x in ratios); greater=sum(x>1 for x in ratios)
                report['metrics'][metric]={'median_ratio':statistics.median(ratios),'median_left':statistics.median(p['left'] for p in pairs),'median_right':statistics.median(p['right'] for p in pairs),'left_first_pairs':sum(p['first_arm']==expected_arms[0] for p in pairs),'right_first_pairs':sum(p['first_arm']==expected_arms[1] for p in pairs),'less':less,'equal':equal,'greater':greater,'pairs':pairs}
                if stage=='aa' and metric in bounds:
                    median=statistics.median(ratios); passed=bounds[metric][0]<=median<=bounds[metric][1]
                    gate=next(c for c in recorded_gate['cases'] if c['workload']==workload and c['clients']==clients)['gates'][metric]
                    check(close(gate['median_paired_ratio'],median) and gate['passed']==passed and tuple(gate['inclusive_bounds'])==bounds[metric], 'aa_gate', f'{workload}/{clients}/{metric} independent gate')
                    check(passed, 'aa_gate', f'{workload}/{clients}/{metric} original median threshold met')
                check(report['metrics'][metric]['left_first_pairs']==3 and report['metrics'][metric]['right_first_pairs']==3, 'schedule', f'{stage}/{workload}/{clients}/{metric} balanced pair ordering')
            (aa if stage=='aa' else ab).append(report)

    review={
      'schema':'pr158-f-modularity-independent-review-v1',
      'archive':{'path':str(ZIP),'sha256':archive_sha,'bytes':archive_size,'members':len(names),'uncompressed_bytes':sum(i.file_size for i in z.infolist()),'CRC_and_all_included_members_hashed':True,'omitted_dependency_files':len(omitted),'omitted_dependency_bytes':sum(inv[n]['bytes'] for n in omitted)},
      'run':orchestration['run'],'product':BASE,'study':STUDY,
      'checks':dict(checks),'checks_total':sum(checks.values()),'errors':errors,'success':not errors,
      'actual_features':raw_features,'source_files_checked_against_git':len(source_map),'external_dependency_receipts_per_arm':len(dependency_maps['full']),
      'build_profile':{'actual_cargo_json':'O3, debuginfo0, debug_assertions false, overflow_checks false, test false, edition2024','lto_and_cgu':'Requested LTO=off and CGU128 in controlled build environment; nonverbose build logs do not independently preserve full rustc invocation. Direct wire rustc argv contains both.'},
      'binary_sizes':{arm:z.getinfo('builds/'+arm+'/server').file_size for arm in ['full','reduced']},
      'actual_cells':len(rows),'actual_client_runs':len(sample_records),'aa_cells':sum(r['stage']=='aa' for r in rows),'ab_cells':sum(r['stage']=='ab' for r in rows),'sample_ranges':{'per_client_seconds':[min(x['seconds'] for x in sample_records),max(x['seconds'] for x in sample_records)],'per_client_batches':[min(x['batches'] for x in sample_records),max(x['batches'] for x in sample_records)],'pooled_batches':[min(r['batches'] for r in rows),max(r['batches'] for r in rows)]},
      'request_bytes_per_command':{k:sorted(v) for k,v in client_request_bytes.items()},
      'AA':aa,'AB':ab,'AA_individual_pairs_outside_median_gate_bounds':bad_pairs,
      'resources':{'cpu_masks':meta['cpu_masks'],'original_affinity':meta['original_affinity'],'cpu_placement':meta['cpu_placement'],'cpu_siblings':meta['cpu_siblings']},
      'limitations':[
        'Attempt1 AA MIX50/C4 P99 median1.3240636 and zero AB remain an independent failed experiment; this review does not re-read its archive and does not replace, pool, drift-correct, or erase it.',
        'Same b266 source, standalone native Memory TCP, GET/MIX50 C1/C4 P16 32-byte values; no main-to-PR, active Cluster/Replication/Sentinel, Embedded, Write/Sync or durability throughput claim.',
        'P99 is nearest-rank pooled whole-batch closed-loop latency including exact reply checks. CPU is server-only; no client CPU, network byte or zero cost-transfer conclusion.',
        'RSS/PSS are measured-end process endpoints. Static ELF size is distinct from resident memory; no steady-state/peak or allocation claim.',
        'All dependency byte hashes were validated on runner and raw receipts are retained; excluded dependency binaries cannot be rehashed offline from this ZIP. Included two server ELFs and wire ELF were independently rehashed here.',
        'C4 clients share two logical CPUs of one physical core; owner and orchestration may share an SMT group. Affinity is not host-core reservation. Six descriptive pairs do not establish statistical confidence or production tail behavior.',
        'Zero driver exit and final-value oracle are enforced by frozen executed harness and successful orchestration, supported by original per-client events; the archive does not contain every measured reply byte.',
      ]}
    OUT.parent.mkdir(parents=True,exist_ok=True)
    OUT.write_text(json.dumps(review,ensure_ascii=False,indent=2)+'\n')
    concise={'success':not errors,'checks_total':sum(checks.values()),'errors':errors,'source_files':len(source_map),'actual_cells':len(rows),'actual_clients':len(sample_records),'sample_ranges':review['sample_ranges'],'omitted_dependencies':len(omitted),'aa_individual_outside_bounds':len(bad_pairs),'AB':[{'case':r['workload']+f'-c{r["clients"]}','metrics':{k:{q:v[q] for q in ['median_ratio','median_left','median_right','less','equal','greater']} for k,v in r['metrics'].items() if k!='owner_cpu_ns_per_command'}} for r in ab]}
    print(json.dumps(concise,ensure_ascii=False,indent=2))
    sys.exit(1 if errors else 0)
