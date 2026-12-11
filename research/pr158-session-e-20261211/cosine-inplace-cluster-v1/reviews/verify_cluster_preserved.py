#!/usr/bin/env python3
"""Independent bounded cosine cluster audit; no archived harness or product runs."""
import argparse
import binascii
import hashlib
import json
import math
from pathlib import Path, PurePosixPath
import re
import shlex
import statistics
import struct
import zipfile

REFS = {'baseline': ('5699fc94e7710cb2545d1ae94d2f4383583ff3f3', 'd05e67f35b9c7b5ce5c1282b85b9b94fae2ecf79'),
        'cosine': ('8aa3052c902ba23257fcc59b21bb217742c8c6cc', '5da5ff82ad607e01e3f4b5200bdfd93af3a2825f')}
PROFILE = {'opt_level': 3, 'lto': 'off', 'debug': 0, 'codegen_units': 128, 'jobs': 2}
FEATURES = sorted('fixed-clock json key-watch persistence probabilistic search timeseries vector'.split())
SERVER_FEATURES = sorted('default probabilistic sentinel timeseries vector'.split())
BOUNDS = {'ops_per_second': (0.95, 1.05), 'cpu_ns_per_op': (0.95, 1.05),
          'combined_cpu_ns_per_op': (0.95, 1.05), 'p99_ns': (0.85, 1.15)}
CASES = [{'label': 'cluster-hash-cosine-d16', 'per_primary': 1024, 'dimension': 16, 'k': 10},
         {'label': 'cluster-hash-cosine-d256', 'per_primary': 256, 'dimension': 256, 'k': 10}]
EXPECTED_HARNESS = {
    'cosine_study.py': '190081a1bdbcf7a6c73b264e42fb71c08cde150880dcd7b287c07fb619e15412',
    'cosine_semantics.py': 'c672203ddc382a7edad73412c833b2876d8550451b537aaf0cf7305035a180a4',
    'cosine_cluster_perf.py': '17e48766795741d6f1d41364750fbb21a1c3fd2d393cbc0416d0b45a65f4cf75',
    'cosine_cluster.py': 'a71c173b4e5bc48604506e8daee811a1a2bb1877a4d440791c90fb8b48f07ffb',
    'cosine_plans.py': '21a7fa6d901e84f38f9861b80c38a1e716f576bcf3a11d90beae1292504b8831',
    'cosine_native_driver.rs': 'ad9803f89bdb169cbc4807e3e2c874358afcee98afb4f9ebc2bfa6b11d475099',
    'cosine_cluster_perf_checks.py': '04de1fd42a1925cfaa126168ddb9afe7583ed69d9b589722dddc56211e8aecfe',
    'frozen-helpers.tar.xz': 'de439091f6918c34cb7386ec9fc8c12dbf3c74ece72a8436e5f7bf5f7b852d3b',
    'frozen-helper-receipts.json': '59c6432085e194bad82e375f1d0d822a879e7bf9cce633b8369d8807ac287af5'}
REQUIRED = ['native::search::' + name for name in (
    'cosine_query_tests::flat_query_norm_matches_original_distance_bits_for_every_precision',
    'cosine_query_tests::flat_query_norm_preserves_large_dimension_accumulation_and_other_metrics',
    'cosine_query_tests::flat_cosine_preparation_reuses_query_allocation_once',
    'cosine_query_tests::flat_cosine_document_order_matches_old_metric_through_updates',
    'cosine_query_tests::flat_cosine_nonfinite_hash_rows_keep_full_result_bits',
    'cosine_query_tests::flat_cosine_empty_paths_keep_blob_validation_and_deadlines',
    'vector_selection_tests::flat_vector_prefix_matches_full_sort_with_filters_and_ranges',
    'vector_selection_tests::flat_vector_selection_retains_nonfinite_total_order_and_key_ties',
    'vector_selection_tests::flat_json_selection_uses_document_minima_through_updates_and_reinsertion',
    'vector_selection_tests::zero_vector_prefix_keeps_blob_validation_and_deadline_errors',
    'vector_selection_tests::graph_vector_prefix_matches_old_candidates_after_filter_growth_and_ranges')]


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def close(a, b):
    return math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-9)


def option(words, key):
    found = [words[i + 1] for i, word in enumerate(words[:-1]) if word == key]
    require(len(found) <= 1, 'Duplicate compiler option')
    return found[0] if found else None


def compiler_flags(words, features=None):
    settings = {}
    for i, word in enumerate(words[:-1]):
        if word == '-C':
            key, _, value = words[i + 1].partition('=')
            settings.setdefault(key, []).append(value)
    for key, value in [('opt-level', '3'), ('lto', 'off'), ('codegen-units', '128')]:
        require(settings.get(key) == [value], 'Actual compiler profile differs: ' + key)
    require(settings.get('debuginfo', []) in ([], ['0']) and '--test' not in words, 'Wrong binary mode')
    require(option(words, '--target') in (None, 'x86_64-unknown-linux-gnu'), 'Wrong actual compiler target')
    if features is not None:
        actual = sorted(words[i + 1][9:-1] for i, word in enumerate(words[:-1])
                        if word == '--cfg' and words[i + 1].startswith('feature="'))
        require(actual == features, 'Actual cfg feature closure differs')
    return settings


def verify_plan(plan):
    case = plan['case']
    require(case in CASES and len(plan['documents']) == 3 * case['per_primary'], 'Fixture dimensions changed')
    docs = plan['documents']
    require(len({d['key'] for d in docs}) == len(docs), 'Duplicate fixture key')
    for node in range(3):
        selected = [d for d in docs if d['node'] == node]
        require([d['sequence'] for d in selected] == list(range(1, case['per_primary'] + 1)), 'Local write sequence differs')
    for doc in docs:
        tag = doc['key'].split('{', 1)[1].split('}', 1)[0].encode()
        slot = binascii.crc_hqx(tag, 0) % 16384
        lo, hi = [(0, 5460), (5461, 10922), (10923, 16383)][doc['node']]
        require(lo <= slot <= hi and len(doc['points']) == 1 and len(doc['points'][0]) == case['dimension']
                and set(doc['points'][0]) <= {-1, 1}, 'Wrong slot or signed-vector fixture')
    require(len(plan['queries']) == 8, 'Query cycle changed')
    for query in plan['queries']:
        spec = query['spec']
        require(spec['filter'] == 'all' and spec['radius'] is None and spec['k'] == 10
                and spec['page'] == [0, 10] and len(spec['query']) == case['dimension']
                and set(spec['query']) <= {-1, 1}, 'Query dimensions changed')
        request = ['FT.SEARCH', plan['index'], '(*)=>[KNN 10 @v $q AS distance]',
                   'SORTBY', 'distance', 'ASC', 'RETURN', 1, 'distance', 'PARAMS', 2,
                   'q', struct.pack('<' + 'f' * case['dimension'], *spec['query']),
                   'LIMIT', 0, 10, 'DIALECT', 2, 'TIMEOUT', 0]
        require(query['request_hex'] == [(v if isinstance(v, bytes) else str(v).encode()).hex()
                                        for v in request], 'Wire request differs from declared query')
        scored = [(doc, 2 * sum(a != b for a, b in zip(doc['points'][0], spec['query'], strict=True)) / case['dimension']) for doc in docs]
        local = [sorted([pair for pair in scored if pair[0]['node'] == node],
                        key=lambda pair: (pair[1], pair[0]['sequence'], pair[0]['key'].encode()))[:10] for node in range(3)]
        merged = sorted([pair for group in local for pair in group], key=lambda pair: (pair[1], pair[0]['key'].encode()))[:10]
        response = {'total': len(merged), 'hits': [{'key': d['key'], 'distance': distance} for d, distance in merged]}
        require(response == query['oracle']['response'], 'Independent integer/local/global oracle differs')
        candidates = [[{'key': d['key'], 'distance': distance, 'sequence': d['sequence']} for d, distance in group] for group in local]
        require(candidates == query['oracle']['local_candidates'], 'Local-prefix oracle differs')
        def bulk(value):
            return ['$', value.encode().hex()]
        items = [[':', str(len(merged))]]
        for doc, distance in merged:
            items.extend([bulk(doc['key']), ['*', [bulk('distance'), bulk(format(distance, '.15g'))]]])
        require(query['expected_frame'] == ['*', items], 'Full typed response oracle differs')


def metrics(row, ticks):
    measured = row['measured']
    n, elapsed = measured['operations'], measured['elapsed_ns']
    require(n > 0 and elapsed >= 5_000_000_000 and measured['all_replies_verified'], 'Invalid measured interval')
    require(row['measurement_finished_ns'] - row['measurement_started_ns'] == elapsed, 'Clock interval differs')
    bins = measured['histogram']
    require(sum(count for _, count in bins) == n and [i for i, _ in bins] == sorted({i for i, _ in bins})
            and all(0 <= i < 65536 and count > 0 for i, count in bins), 'Histogram invalid')
    rank = (99 * n + 99) // 100
    for index, count in bins:
        rank -= count
        if rank <= 0:
            exponent = max(0, index // 1024 - 1)
            lower = (index - exponent * 1024) << exponent
            upper = lower + (1 << exponent) - 1
            break
    require(measured['p99_ns'] == row['p99_ns'] == upper and measured['p99_ns_lower'] == row['p99_ns_lower'] == lower, 'P99 differs')
    before, after = row['snapshots']['before'], row['snapshots']['after']
    require(before['finished_ns'] <= row['measurement_started_ns'] and row['measurement_finished_ns'] <= after['started_ns'], 'Snapshot timing differs')
    tick = 1e9 / ticks
    require(row['cpu_tick_ns'] == tick, 'CPU tick frequency differs')
    cpu, rss, pss = 0, 0, 0
    for i, (a, b) in enumerate(zip(before['servers'], after['servers'], strict=True)):
        delta = b['cpu_ticks'] - a['cpu_ticks']
        require(delta >= 0 and a['starttime_ticks'] == b['starttime_ticks'], 'Primary identity/counter changed')
        record = row['servers'][i]
        require(record['cpu_delta_ticks'] == delta and close(record['cpu_ns_per_op'], delta * tick / n)
                and close(record['cpu_two_sample_resolution_ns_per_op'], 2 * tick / n)
                and record['rss_kib'] == b['VmRSS'] and record['pss_kib'] == b['Pss'], 'Primary metric differs')
        cpu += delta
        rss += b['VmRSS']
        pss += b['Pss']
    require(len(row['servers']) == 3, 'Wrong process scope')
    a, b = before['client'], after['client']
    client = b['cpu_ticks'] - a['cpu_ticks']
    require(client >= 0 and a['starttime_ticks'] == b['starttime_ticks'], 'Client identity/counter changed')
    require(row['client']['cpu_delta_ticks'] == client
            and close(row['client']['cpu_ns_per_op'], client * tick / n)
            and close(row['client']['cpu_two_sample_resolution_ns_per_op'], 2 * tick / n)
            and row['client']['rss_kib'] == b['VmRSS'] and row['client']['pss_kib'] == b['Pss'], 'Client metric differs')
    expected = {'ops_per_second': n * 1e9 / elapsed, 'p99_ns': upper, 'p99_ns_lower': lower,
        'cpu_ns_per_op': cpu * tick / n, 'client_cpu_ns_per_op': client * tick / n,
        'combined_cpu_ns_per_op': (cpu + client) * tick / n,
        'rss_kib': rss, 'pss_kib': pss, 'client_rss_kib': b['VmRSS'], 'client_pss_kib': b['Pss'],
        'combined_rss_kib': rss + b['VmRSS'], 'combined_pss_kib': pss + b['Pss']}
    require(all(close(row[k], v) for k, v in expected.items()), 'Recomputed metric differs')
    require(row['cpu_delta_ticks'] == cpu and close(row['cpu_two_sample_resolution_ns_per_op'], 6 * tick / n)
            and close(row['combined_two_sample_resolution_ns_per_op'], 8 * tick / n), 'Aggregate counter resolution differs')
    require(row['queries_per_coordinator'] == [n // 3 + (i < n % 3) for i in range(3)], 'Coordinator schedule differs')
    return {'case': row['case']['label'], 'role': row['role'], 'repetition': row['repetition'],
            'operations': n, 'elapsed_ns': elapsed, 'metrics': expected}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('--inspection', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--derivation', type=Path, required=True)
    args = parser.parse_args()
    inspection = json.loads(args.inspection.read_text())
    members = inspection['members']
    derivation = json.loads(args.derivation.read_text())
    original = derivation['original_artifact']
    require(inspection['artifact_id'] == original['id'] == 16532276985, 'Wrong original artifact')
    require(inspection['archive_sha256'] == original['sha256'] ==
            '12874c9e07e8c9e18452beb865b896633f0d7659dc1c52895ed73c5ab7835be0', 'Wrong original identity')
    require(inspection['archive_bytes'] == original['bytes'] == 58135290, 'Wrong original byte receipt')
    omitted = {row['name']: row for row in derivation['omitted_elf_members']}
    require(set(omitted) == {'builds/baseline/server', 'builds/cosine/server',
            'builds/baseline/drivers/service-driver', 'builds/cosine/drivers/service-driver'}, 'Wrong omitted set')
    for name, record in omitted.items():
        require({key: value for key, value in record.items() if key != 'name'} == members[name], 'ELF prior receipt differs')
    preserved = derivation['preserved_archive']
    require(args.archive.stat().st_size == preserved['bytes'], 'Preserved archive size changed')
    with args.archive.open('rb') as source:
        require(hashlib.file_digest(source, 'sha256').hexdigest() == preserved['sha256'], 'Preserved archive SHA changed')
    checked, builds, observations, panels = [], {}, [], {}
    with zipfile.ZipFile(args.archive) as z:
        require(len(z.namelist()) == len(set(z.namelist())) == preserved['members'] == 532, 'Preserved member set differs')
        require(set(z.namelist()) == set(members) - set(omitted) and len(members) == 536, 'Missing or additional members')
        preserved_bytes = 0
        for info in z.infolist():
            name = PurePosixPath(info.filename)
            require(not name.is_absolute() and '..' not in name.parts, 'Unsafe preserved member name')
            require(info.file_size == members[info.filename]['bytes'], 'Preserved member size changed')
            with z.open(info) as source:
                require(hashlib.file_digest(source, 'sha256').hexdigest() == members[info.filename]['sha256'],
                        'Preserved member SHA changed')
            preserved_bytes += info.file_size
        require(preserved_bytes == preserved['uncompressed_bytes'] == 20616060, 'Preserved byte total differs')
        def load(name):
            return json.loads(z.read(name))
        result, declaration = load('result.json'), load('declaration.json')
        prefix = str(PurePosixPath(result['declaration']['path']).parent) + '/'
        def relative(path):
            require(path.startswith(prefix), 'Receipt outside recorded output')
            return path[len(prefix):]
        def receipt(row):
            name = relative(row['path'])
            require(members[name]['sha256'] == row['sha256'] and ('bytes' not in row or members[name]['bytes'] == row['bytes']), 'Receipt mismatch: ' + name)
            checked.append(name)
            return name
        receipt(result['declaration'])
        require(declaration['profile'] == PROFILE and declaration['cases'] == CASES, 'Protocol differs')
        require(declaration['core_features_exact'] == FEATURES
                and declaration['server_features_exact'] == SERVER_FEATURES, 'Declared feature closure differs')
        for role, (commit, tree) in REFS.items():
            require(declaration['refs'][role]['commit'] == commit and declaration['refs'][role]['tree'] == tree, 'Wrong source pair')
        require(declaration['refs']['cosine']['expected_parent'] == REFS['baseline'][0], 'Wrong candidate parent')
        for row in load('harness-manifest.json'):
            receipt(row)
        for name, expected_sha in EXPECTED_HARNESS.items():
            require(members['harness/' + name]['sha256'] == expected_sha, 'Reviewed executable input changed: ' + name)
        require(members['harness/native_driver.rs']['sha256'] == EXPECTED_HARNESS['cosine_native_driver.rs'], 'Native alias differs')
        pins = load('harness/frozen-helper-receipts.json')['files']
        require(len(pins) == 16, 'Frozen helper set differs')
        for pin in pins:
            entry = members['harness/' + pin['destination']]
            require(entry['sha256'] == pin['sha256'] and entry['bytes'] == pin['bytes'], 'Frozen helper differs')
        gate = load('semantic-gate-used.json')['result']
        require(gate['passed'] is True and gate['commit'] == REFS['cosine'][0] and gate['tree'] == REFS['cosine'][1]
                and gate['core_features'] == FEATURES and gate['profile'] == PROFILE and gate['test_mode'] is True
                and gate['required_tests_ok'] == REQUIRED, 'Wrong optimized semantic receipt')
        require('release: 1.100.0' in result['toolchain']['rustc'].splitlines()
                and 'host: x86_64-unknown-linux-gnu' in result['toolchain']['rustc'].splitlines(), 'Wrong toolchain')
        for role, (commit, tree) in REFS.items():
            manifest = load(receipt(result['builds'][role]))
            require(manifest['complete'] and manifest['sources_unchanged'] and manifest['ref']['commit'] == commit
                    and manifest['ref']['tree'] == tree and manifest['profile'] == PROFILE, 'Incomplete/wrong build')
            require(manifest['core_features'] == FEATURES and manifest['server_features'] == SERVER_FEATURES, 'Wrong feature closure')
            before, after = [load(receipt(manifest[key])) for key in ('source_before', 'source_after')]
            require(before['tracked_files'] == after['tracked_files'] and before['head'] == after['head'] == commit
                    and before['tree'] == after['tree'] == tree and not before['dirty_status'] and not after['dirty_status'], 'Source changed')
            server_path = receipt(manifest['server'])
            require(server_path in omitted and omitted[server_path]['sha256'] == manifest['server']['sha256'],
                    'Excluded server must bind to its prior full-stream receipt')
            driver = load(receipt(manifest['driver_manifest']))
            require(driver['selected_drivers'] == ['service'] and driver['metadata_only'] is False, 'Wrong driver set/mode')
            image = driver['drivers']['service']
            require(members[relative(image['path'])]['sha256'] == image['artifact_sha256']
                    and members['harness/service_driver.rs']['sha256'] == image['source_sha256'], 'Driver identity differs')
            for command in driver['commands']:
                compiler_flags(command)
            actual = load(receipt(result['actual_product_profiles'][role]))
            require(actual['passed'] and actual['profile'] == PROFILE and actual['test_mode'] is False
                    and actual['frozen_build_manifest'] == result['builds'][role], 'Wrong actual-build receipt')
            stderr = re.sub(r'\x1b\[[0-9;]*m', '', z.read(receipt(actual['cargo_stderr'])).decode())
            commands = [shlex.split(line.split('Running `', 1)[1].rsplit('`', 1)[0]) for line in stderr.splitlines()
                        if 'Running `' in line and ('--crate-name nazo_state ' in line or '--crate-name nazo_state_server ' in line)]
            require(len(commands) == 3, 'Missing/ambiguous actual product commands')
            cargo = [json.loads(line) for line in z.read(receipt(manifest['cargo_json'])).splitlines() if line.startswith(b'{')]
            require([row for row in cargo if row.get('reason') == 'build-finished'] == [{'reason': 'build-finished', 'success': True}], 'Cargo did not finish')
            for target, kind, features in [('nazo_state', 'lib', FEATURES), ('nazo_state_server', 'lib', SERVER_FEATURES), ('nazo-state-server', 'bin', SERVER_FEATURES)]:
                artifacts = [row for row in cargo if row.get('reason') == 'compiler-artifact' and row['target']['name'] == target and row['target']['kind'] == [kind]]
                require(len(artifacts) == 1 and artifacts[0]['features'] == features and artifacts[0]['profile'] ==
                        {'opt_level': '3', 'debuginfo': 0, 'debug_assertions': False, 'overflow_checks': False, 'test': False}, 'Wrong actual Cargo artifact')
                selected = [words for words in commands if option(words, '--crate-name') == target.replace('-', '_') and option(words, '--crate-type') == kind]
                require(len(selected) == 1 and result['toolchain']['rustc_executable']['path'] in selected[0], 'Wrong compiler command')
                compiler_flags(selected[0], features)
            builds[role] = {'commit': commit, 'tree': tree, 'server': manifest['server'], 'service_driver': image,
                            'worktree': manifest['worktree'], 'actual_commands_checked': 3}
        require(len({b['worktree'] for b in builds.values()}) == 1, 'Source path differs')
        expected_stages = [(f'preflight-{role}-{case["label"]}', role, case, 0, 'preflight')
                           for role in REFS for case in CASES]
        for panel, roles in [('cluster-aa', ['baseline_a', 'baseline_b']), ('cluster-ab', ['baseline', 'cosine'])]:
            for rep in range(4):
                for offset, case in enumerate(CASES):
                    for role in (roles if (rep + offset) % 2 == 0 else roles[::-1]):
                        ordinal = len([s for s in expected_stages if s[0].startswith(panel + '-')])
                        expected_stages.append((f'{panel}-{ordinal:02}-{case["label"]}-{role}', role, case, rep, 'timed'))
        require(len(result['stages']) in (20, 36), 'Incomplete cluster study needs raw-failure attribution before complete-panel statistics')
        require([s['name'] for s in result['stages']] == [s[0] for s in expected_stages[:len(result['stages'])]], 'Stage sequence differs')
        last_stopped, trace_queries, verified_plans, raw_panels = 0, 0, set(), {}
        for stage, expected in zip(result['stages'], expected_stages):
            require(stage['complete'], 'Incomplete window')
            row = load(receipt(stage['result']))
            name, role, case, rep, mode = expected
            require(row['case'] == case and row['role'] == role and row['repetition'] == rep and row['mode'] == mode
                    and row['complete'] and row['verified'] and row['children_exit_confirmed'] and 'error' not in row, 'Window identity/completion differs')
            require(row['preflight_queries_verified'] == 24 and len(row['nodes']) == 3, 'Wrong preflight scope')
            product = builds['cosine' if role == 'cosine' else 'baseline']
            require(row['binary']['sha256'] == product['server']['sha256']
                    and all(n['running_elf']['sha256'] == product['server']['sha256'] and 'exit_code' in n and not n['exited_before_cleanup'] for n in row['nodes']), 'Running ELF/cleanup differs')
            plan = load(receipt(row['plan']))
            if row['plan']['sha256'] not in verified_plans:
                verify_plan(plan)
                verified_plans.add(row['plan']['sha256'])
            require(row['seed_count'] == len(plan['documents']), 'Wrong fixture size')
            trace = [json.loads(line) for line in z.read(receipt(row['setup_trace'])).splitlines()]
            starts = [event['monotonic_ns'] for event in trace if event['event'] == 'process_started']
            stops = [event['monotonic_ns'] for event in trace if event['event'] == 'process_stopped']
            require(len(starts) == len(stops) == 3 and last_stopped < min(starts), 'Clusters overlapped')
            last_stopped = max(stops)
            seen = [event for event in trace if event.get('case', '').startswith('preflight query ')]
            require(len(seen) == 24 and {(e['node'], int(e['case'].split()[-1])) for e in seen} == {(n, q) for n in range(3) for q in range(8)}, 'Trace preflight missing')
            for event in seen:
                query = plan['queries'][int(event['case'].split()[-1])]
                require(event['request_hex'] == query['request_hex'] and event['response'] == query['expected_frame'], 'Observed full response differs')
            trace_queries += len(seen)
            if mode == 'timed':
                observation = metrics(row, result['host_start']['clock_ticks'])
                observation['panel'] = 'cluster-aa' if name.startswith('cluster-aa-') else 'cluster-ab'
                observations.append(observation)
                raw_panels.setdefault(observation['panel'], []).append(row)
        for panel, roles in [('cluster-aa', ['baseline_a', 'baseline_b']), ('cluster-ab', ['baseline', 'cosine'])]:
            rows = [row for row in observations if row['panel'] == panel]
            if not rows:
                require(panel == 'cluster-ab' and not any(n.startswith('runs/cluster-ab') for n in members), 'Unexpected missing panel')
                continue
            require(len(rows) == 16, 'Incomplete timed panel')
            schedule = load(f'runs/{panel}/schedule.json')
            require([(r['case'], r['role'], r['repetition']) for r in rows] == [(r['case']['label'], r['role'], r['repetition']) for r in schedule], 'Raw schedule differs')
            retained_rows = [json.loads(line) for line in z.read(f'runs/{panel}/runs.jsonl').splitlines()]
            require(len(retained_rows) == len(raw_panels[panel]) and all(
                retained == dict(original, ordinal=ordinal)
                for ordinal, (retained, original) in enumerate(zip(retained_rows, raw_panels[panel], strict=True))),
                'Retained aggregate rows differ from window results')
            summary = load(receipt(result[panel]))
            require([case['label'] for case in summary['cases']] == [case['label'] for case in CASES], 'Summary case set/order differs')
            cases, passed = {}, True
            for case in summary['cases']:
                selected = [row for row in rows if row['case'] == case['label']]
                pairs = []
                for rep in range(4):
                    pair = {row['role']: row for row in selected if row['repetition'] == rep}
                    require(set(pair) == set(roles), 'Role pair incomplete')
                    pairs.append({key: pair[roles[1]]['metrics'][key] / value for key, value in pair[roles[0]]['metrics'].items() if value > 0})
                medians = {key: statistics.median(pair[key] for pair in pairs) for key in pairs[0]}
                require(all(close(medians[k], v) for k, v in case['median_ratios'].items())
                        and close(medians['combined_cpu_ns_per_op'], case['combined_cpu']['median_ratio']), 'Summary median differs')
                require(len(case['pairs']) == len(case['combined_cpu']['pairs']) == 4, 'Summary pairs missing')
                for rep, pair in enumerate(case['pairs']):
                    require(pair['repetition'] == rep
                            and pair['order'] == [r['role'] for r in selected if r['repetition'] == rep]
                            and all(close(pairs[rep][key], value) for key, value in pair['ratios'].items()),
                            'Recorded paired ratios or directions differ')
                    combined = case['combined_cpu']['pairs'][rep]
                    require(combined['repetition'] == rep
                            and close(combined['ratio'], pairs[rep]['combined_cpu_ns_per_op']), 'Combined pair differs')
                gates = {key: lo <= medians[key] <= hi for key, (lo, hi) in BOUNDS.items()} if panel.endswith('-aa') else {}
                for key, gate in case['gates'].items():
                    require(tuple(gate['inclusive_bounds']) == BOUNDS[key] and gate['passed'] == gates[key]
                            and close(gate['median_ratio'], medians[key]), 'Gate changed')
                require(set(case['gates']) == set(gates), 'Missing gate')
                floor = all(row['operations'] >= 10000 for row in selected)
                require(case['p99_sample_floor'] == 10000 and case['p99_sample_floor_met'] == floor, 'P99 sampling statement differs')
                require(case['p99_sample_counts'] == {role: [r['operations'] for r in selected if r['role'] == role] for role in roles}, 'Sample counts differ')
                require(case['passed'] == all(gates.values()), 'Case acceptance differs')
                passed &= all(gates.values())
                cases[case['label']] = {'median_ratios': medians, 'pair_ratios': pairs, 'gates': gates,
                    'sample_counts': case['p99_sample_counts'], 'p99_sample_floor_met': floor,
                    'median_absolute': {role: {key: statistics.median(r['metrics'][key] for r in selected if r['role'] == role) for key in medians} for role in roles}}
            require(summary['passed'] == passed, 'Panel acceptance differs')
            panels[panel] = {'passed': passed, 'cases': cases}
        if panels['cluster-aa']['passed']:
            require('cluster-ab' in panels and result['status'] == 'completed', 'A/A passed but full A/B missing; attribute interruption separately')
        else:
            require('cluster-ab' not in panels and result['status'] == 'failed'
                    and 'A/A metric or combined CPU gate failed' in result['failure']['message'], 'Wrong A/A failure handling')
        report = {'independent_audit_passed': True, 'run': 48802012398, 'artifact_id': inspection['artifact_id'],
            'archive_sha256': inspection['archive_sha256'], 'study_status': result['status'], 'failure': result.get('failure'),
            'builds': builds, 'profile': PROFILE, 'checked_receipts': checked, 'oracle_plans_recomputed': len(verified_plans),
            'fresh_clusters_verified': len(result['stages']), 'traced_preflight_responses_verified': trace_queries,
            'both_source_case_preflight_responses': 96, 'timed_windows': len(observations),
            'timed_operations': sum(r['operations'] for r in observations),
            'actual_timed_seconds': sum(r['elapsed_ns'] for r in observations) / 1e9,
            'AB_windows': sum(r['panel'] == 'cluster-ab' for r in observations),
            'panels': panels, 'observations': observations,
            'limits': 'Timed responses validated by frozen harness but not individually archived; loopback/one Python client; peer bytes unavailable; no automatic improvement verdict.',
            'evidence_scope': {'preserved_archive_sha256': preserved['sha256'],
                'preserved_nonelf_members_rehashed': 532, 'excluded_elf_bodies_rehashed_offline': 0,
                'excluded_elf_prior_receipts_bound': list(omitted.values()),
                'original_zip_container_rehashed_offline': False,
                'original_full_stream_auditor_sha256': derivation['original_full_stream_review']['auditor_sha256'],
                'statement': 'Original ZIP and four ELF bodies are absent; only retained member bytes are rehashed. Numeric recomputation uses unchanged audit formulas.'},
            'auditor_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(), 'product_execution': False}
        args.output.write_text(json.dumps(report, indent=2) + '\n')
        print(json.dumps({k: v for k, v in report.items() if k not in ('builds', 'checked_receipts', 'observations', 'panels')}, indent=2))
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
