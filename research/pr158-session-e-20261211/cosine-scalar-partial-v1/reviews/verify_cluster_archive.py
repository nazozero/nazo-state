#!/usr/bin/env python3
"""Independent source/binary/response/tick/histogram/AA audit; no archived code runs."""
from pathlib import Path, PurePosixPath
import hashlib
import json
import math
import shlex
import statistics
import zipfile

base = Path(__file__).resolve().parent
inspection = json.loads((base / 'cluster-artifact-inspection.json').read_text())
members = inspection['members']
profile = {'opt_level': 3, 'lto': 'off', 'debug': 0, 'codegen_units': 128, 'jobs': 2}
features = ['fixed-clock', 'json', 'key-watch', 'persistence', 'probabilistic', 'search', 'timeseries', 'vector']
server_features = ['default', 'probabilistic', 'sentinel', 'timeseries', 'vector']
refs = {'baseline': ('1395340ae7d4c9235f27a489a42c68c9feec4766', '1560c8fd012ad41a0f1f6000dc2d154400af66f4'),
        'cosine': ('5699fc94e7710cb2545d1ae94d2f4383583ff3f3', 'd05e67f35b9c7b5ce5c1282b85b9b94fae2ecf79')}
checked = []

def close(a, b):
    return math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-9)

with zipfile.ZipFile(base / 'cosine-cluster-perf-48795292195.zip') as archive:
    def load(name):
        return json.loads(archive.read(name))
    result, declaration = load('result.json'), load('declaration.json')
    prefix = str(PurePosixPath(result['declaration']['path']).parent) + '/'
    def relative(path):
        assert path.startswith(prefix), path
        return path[len(prefix):]
    def receipt(row):
        name = relative(row['path'])
        assert members[name]['sha256'] == row['sha256'], name
        assert 'bytes' not in row or members[name]['bytes'] == row['bytes'], name
        checked.append(name)
        return name
    receipt(result['declaration'])
    for row in load('harness-manifest.json'):
        receipt(row)
    builds = {}
    for role, (commit, tree) in refs.items():
        manifest = load(receipt(result['builds'][role]))
        assert manifest['complete'] and manifest['sources_unchanged']
        assert manifest['ref']['commit'] == commit and manifest['ref']['tree'] == tree
        assert manifest['profile'] == profile
        assert manifest['core_features'] == features and manifest['server_features'] == server_features
        before, after = [load(receipt(manifest[key])) for key in ('source_before', 'source_after')]
        assert before['tracked_files'] == after['tracked_files']
        assert before['head'] == after['head'] == commit and before['tree'] == after['tree'] == tree
        assert not before['dirty_status'] and not after['dirty_status']
        receipt(manifest['server'])
        driver = load(receipt(manifest['driver_manifest']))
        assert driver['selected_drivers'] == ['service']
        service = driver['drivers']['service']
        assert members[relative(service['path'])]['sha256'] == service['artifact_sha256']
        assert members['harness/service_driver.rs']['sha256'] == service['source_sha256']
        actual = load(receipt(result['actual_product_profiles'][role]))
        assert actual['passed'] and actual['profile'] == profile and actual['test_mode'] is False
        assert actual['frozen_build_manifest'] == result['builds'][role]
        receipt(actual['cargo_stderr'])
        cargo = [json.loads(line) for line in archive.read(receipt(manifest['cargo_json'])).decode().splitlines()
                 if line.startswith('{')]
        assert [row for row in cargo if row.get('reason') == 'build-finished'] == [
            {'reason': 'build-finished', 'success': True}]
        stderr = archive.read(f'builds/{role}/cargo.stderr').decode()
        commands = [shlex.split(line.split('Running `', 1)[1].rsplit('`', 1)[0])
            for line in stderr.splitlines() if 'Running `' in line
            and ('--crate-name nazo_state ' in line or '--crate-name nazo_state_server ' in line)]
        assert len(commands) == 3
        for target, kind, closure in (('nazo_state', 'lib', features),
                ('nazo_state_server', 'lib', server_features), ('nazo-state-server', 'bin', server_features)):
            selected = [row for row in cargo if row.get('reason') == 'compiler-artifact'
                        and row['target']['name'] == target and row['target']['kind'] == [kind]]
            assert len(selected) == 1 and selected[0]['features'] == closure
            assert selected[0]['profile'] == {'opt_level': '3', 'debuginfo': 0,
                'debug_assertions': False, 'overflow_checks': False, 'test': False}
            words, = [words for words in commands if words[words.index('--crate-name') + 1] == target.replace('-', '_')
                      and words[words.index('--crate-type') + 1] == kind]
            assert '--test' not in words and result['toolchain']['rustc_executable']['path'] in words
            codegen = {}
            for i, word in enumerate(words[:-1]):
                if word == '-C':
                    key, _, value = words[i + 1].partition('=')
                    codegen.setdefault(key, []).append(value)
            assert codegen['opt-level'] == ['3'] and codegen['lto'] == ['off']
            assert codegen['codegen-units'] == ['128'] and codegen.get('debuginfo', []) in ([], ['0'])
            assert sorted(words[i + 1][9:-1] for i, word in enumerate(words[:-1])
                if word == '--cfg' and words[i + 1].startswith('feature="')) == closure
        builds[role] = {'commit': commit, 'tree': tree, 'server': manifest['server'],
                        'service_driver': service['artifact_sha256'], 'actual_commands_checked': 3}
    assert len(result['stages']) == 20 and all(stage['complete'] for stage in result['stages'])
    assert not any(name.startswith('runs/cluster-ab') for name in members)
    observations, last_stopped, trace_queries = [], 0, 0
    for stage in result['stages']:
        row = load(receipt(stage['result']))
        assert row['complete'] and row['verified'] and row['children_exit_confirmed'] and 'error' not in row
        assert row['preflight_queries_verified'] == 24 and len(row['nodes']) == 3
        role = 'cosine' if row['role'] == 'cosine' else 'baseline'
        assert row['binary']['sha256'] == builds[role]['server']['sha256']
        assert all(node['running_elf']['sha256'] == builds[role]['server']['sha256']
                   and 'exit_code' in node and not node['exited_before_cleanup'] for node in row['nodes'])
        plan = load(receipt(row['plan']))
        assert row['seed_count'] == len(plan['documents']) == 3 * row['case']['per_primary']
        trace = [json.loads(line) for line in archive.read(receipt(row['setup_trace'])).decode().splitlines()]
        starts = [event['monotonic_ns'] for event in trace if event['event'] == 'process_started']
        stops = [event['monotonic_ns'] for event in trace if event['event'] == 'process_stopped']
        assert len(starts) == len(stops) == 3 and last_stopped < min(starts)
        last_stopped = max(stops)
        observed = [event for event in trace if event.get('case', '').startswith('preflight query ')]
        assert len(observed) == 24
        assert {(event['node'], int(event['case'].split()[-1])) for event in observed} == {
            (node, query) for node in range(3) for query in range(8)}
        for event in observed:
            query = plan['queries'][int(event['case'].split()[-1])]
            assert event['request_hex'] == query['request_hex'] and event['response'] == query['expected_frame']
        trace_queries += len(observed)
        if row['mode'] == 'preflight':
            assert stage['name'].startswith('preflight-')
            continue
        measured = row['measured']
        count, elapsed = measured['operations'], measured['elapsed_ns']
        assert count > 0 and elapsed >= 5_000_000_000 and measured['all_replies_verified']
        assert row['measurement_finished_ns'] - row['measurement_started_ns'] == elapsed
        bins = measured['histogram']
        assert sum(n for _, n in bins) == count and [i for i, _ in bins] == sorted({i for i, _ in bins})
        rank = (count * 99 + 99) // 100
        for index, n in bins:
            assert n > 0 and 0 <= index < 64 * 1024
            rank -= n
            if rank <= 0:
                shift = max(0, index // 1024 - 1)
                lower = (index - shift * 1024) << shift
                upper = lower | ((1 << shift) - 1)
                break
        assert measured['p99_ns'] == row['p99_ns'] == upper
        assert measured['p99_ns_lower'] == row['p99_ns_lower'] == lower
        before, after = row['snapshots']['before'], row['snapshots']['after']
        assert before['finished_ns'] <= row['measurement_started_ns']
        assert row['measurement_finished_ns'] <= after['started_ns']
        tick = row['cpu_tick_ns']
        assert tick == 1e9 / result['host_start']['clock_ticks']
        server_ticks, total_rss, total_pss = 0, 0, 0
        for i in range(3):
            a, b = before['servers'][i], after['servers'][i]
            assert a['starttime_ticks'] == b['starttime_ticks']
            delta = b['cpu_ticks'] - a['cpu_ticks']
            assert delta >= 0 and close(row['servers'][i]['cpu_ns_per_op'], delta * tick / count)
            assert row['servers'][i]['rss_kib'] == b['VmRSS'] and row['servers'][i]['pss_kib'] == b['Pss']
            server_ticks += delta
            total_rss += b['VmRSS']
            total_pss += b['Pss']
        a, b = before['client'], after['client']
        assert a['starttime_ticks'] == b['starttime_ticks']
        client_ticks = b['cpu_ticks'] - a['cpu_ticks']
        expected = {'ops_per_second': count * 1e9 / elapsed, 'p99_ns': upper,
            'cpu_ns_per_op': server_ticks * tick / count, 'client_cpu_ns_per_op': client_ticks * tick / count,
            'combined_cpu_ns_per_op': (server_ticks + client_ticks) * tick / count,
            'rss_kib': total_rss, 'pss_kib': total_pss,
            'combined_rss_kib': total_rss + b['VmRSS'], 'combined_pss_kib': total_pss + b['Pss']}
        assert all(close(row[key], value) for key, value in expected.items())
        assert row['cpu_delta_ticks'] == server_ticks
        assert sum(row['queries_per_coordinator']) == count
        assert max(row['queries_per_coordinator']) - min(row['queries_per_coordinator']) <= 1
        observations.append({'case': row['case']['label'], 'role': row['role'], 'repetition': row['repetition'],
            'operations': count, 'elapsed_ns': elapsed, 'metrics': expected,
            'server_processes': row['servers'], 'client_process': row['client']})
    assert len(observations) == 16 and trace_queries == 480
    labels = [case['label'] for case in declaration['cases']]
    expected_schedule = [(label, role, repetition) for repetition in range(4)
        for offset, label in enumerate(labels)
        for role in (('baseline_a', 'baseline_b') if (repetition + offset) % 2 == 0
                     else ('baseline_b', 'baseline_a'))]
    assert [(row['case'], row['role'], row['repetition']) for row in observations] == expected_schedule
    assert [(row['case']['label'], row['role'], row['repetition'])
            for row in load('runs/cluster-aa/schedule.json')] == expected_schedule
    summary = load(receipt(result['cluster-aa']))
    recomputed = {}
    for case in summary['cases']:
        values = [row for row in observations if row['case'] == case['label']]
        ratios = []
        for repetition in range(4):
            pair = {row['role']: row for row in values if row['repetition'] == repetition}
            assert set(pair) == {'baseline_a', 'baseline_b'}
            ratios.append({metric: pair['baseline_b']['metrics'][metric] / pair['baseline_a']['metrics'][metric]
                for metric in ('ops_per_second', 'cpu_ns_per_op', 'combined_cpu_ns_per_op', 'p99_ns', 'rss_kib', 'pss_kib')})
        medians = {metric: statistics.median(pair[metric] for pair in ratios) for metric in ratios[0]}
        assert all(close(medians[metric], value) for metric, value in case['median_ratios'].items())
        assert close(medians['combined_cpu_ns_per_op'], case['combined_cpu']['median_ratio'])
        failed = []
        for metric, gate in case['gates'].items():
            lo, hi = gate['inclusive_bounds']
            passed = lo <= medians[metric] <= hi
            assert gate['passed'] == passed
            if not passed:
                failed.append(metric)
        assert case['passed'] == (not failed)
        assert not case['p99_sample_floor_met'] and all(row['operations'] < 10_000 for row in values)
        recomputed[case['label']] = {'median_ratios': medians, 'failed_gates': failed,
            'operations_min': min(row['operations'] for row in values),
            'operations_max': max(row['operations'] for row in values), 'all_windows_below_p99_floor': True,
            'pair_ratios': ratios}
    assert summary['passed'] is False and result['status'] == 'failed'
    assert 'A/A metric or combined CPU gate failed' in result['failure']['message']
    report = {'run': 48795292195, 'job': 150020518536, 'artifact': 16528686179,
        'diagnosis': 'AA stability rejection only; no compiler, harness, protocol or child failure; AB never started',
        'source_and_binary_builds': builds, 'profile': profile, 'checked_receipts': checked,
        'fresh_clusters_verified': 20, 'traced_complete_preflight_responses_verified': 480,
        'both_source_case_preflight_responses': 96, 'timed_windows': 16,
        'timed_operations': sum(row['operations'] for row in observations),
        'actual_timed_seconds': sum(row['elapsed_ns'] for row in observations) / 1e9,
        'raw_metric_recalculation': 'all histograms, snapshot CPU/PSS/RSS sums and paired untrimmed medians agree',
        'balanced_schedule': 'all 16 windows match the declared alternating role/case/repetition order',
        'timed_response_limit': 'Per-query checks ran in the frozen audited harness; timed responses are not individually archived',
        'cross_node_bytes': 'not observed', 'AB_windows': 0, 'performance_conclusion': None,
        'cases': recomputed, 'observations': observations}
    (base / 'cluster-independent-review.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({key: value for key, value in report.items()
        if key not in ('checked_receipts', 'observations', 'source_and_binary_builds')}, indent=2))
