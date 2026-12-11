#!/usr/bin/env python3
"""Finite three-primary cosine panel; --plan-only never executes a product."""
import argparse
from contextlib import ExitStack
import copy
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import shutil
import signal
import statistics
import struct
import sys
import time
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
REFS = {
    'baseline': {'commit': '5699fc94e7710cb2545d1ae94d2f4383583ff3f3',
                 'tree': 'd05e67f35b9c7b5ce5c1282b85b9b94fae2ecf79'},
    'cosine': {'commit': '8aa3052c902ba23257fcc59b21bb217742c8c6cc',
               'tree': '5da5ff82ad607e01e3f4b5200bdfd93af3a2825f',
               'expected_parent': '5699fc94e7710cb2545d1ae94d2f4383583ff3f3'},
}
CASES = (
    {'label': 'cluster-hash-cosine-d16', 'per_primary': 1024, 'dimension': 16, 'k': 10},
    {'label': 'cluster-hash-cosine-d256', 'per_primary': 256, 'dimension': 256, 'k': 10},
)
MILLISECONDS = 5000
PAIRS = 4
P99_SAMPLE_FLOOR = 10_000
REQUIRED_TESTS = {
    'native::search::cosine_query_tests::' + name for name in (
        'flat_query_norm_matches_original_distance_bits_for_every_precision',
        'flat_query_norm_preserves_large_dimension_accumulation_and_other_metrics',
        'flat_cosine_preparation_reuses_query_allocation_once',
        'flat_cosine_document_order_matches_old_metric_through_updates',
        'flat_cosine_nonfinite_hash_rows_keep_full_result_bits',
        'flat_cosine_empty_paths_keep_blob_validation_and_deadlines',
    )
} | {
    'native::search::vector_selection_tests::' + name for name in (
        'flat_vector_prefix_matches_full_sort_with_filters_and_ranges',
        'flat_vector_selection_retains_nonfinite_total_order_and_key_ties',
        'flat_json_selection_uses_document_minima_through_updates_and_reinsertion',
        'zero_vector_prefix_keeps_blob_validation_and_deadline_errors',
        'graph_vector_prefix_matches_old_candidates_after_filter_growth_and_ranges',
    )
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


def dependencies(directory):
    sys.path.insert(0, str(directory))
    common = load('cluster_perf_common', directory / 'ci_study.py')
    observer = load('cluster_perf_observer', directory / 'run.py')
    load('plans', directory / 'plans.py')
    model = load('cosine_plans', directory / 'cosine_plans.py')
    routing = load('cluster_perf_routing', directory / 'cosine_cluster.py')
    old = load('cluster_perf_legacy', directory / 'legacy/research/pr158-session-e/cluster_oracle.py')
    return common, observer, model, routing, old


def expected_frame(response):
    def bulk(value):
        return ['$', value.encode().hex()]
    values = [[':', str(response['total'])]]
    for hit in response['hits']:
        values += [bulk(hit['key']), ['*', [bulk('distance'), bulk(format(hit['distance'], '.15g'))]]]
    return ['*', values]


def prepare_case(case, model, routing, old):
    dim, count = case['dimension'], case['per_primary']
    require(dim in (16, 256), 'Only predeclared dyadic cosine dimensions are supported')
    tags = old.slot_tags()
    index = 'e158-cosine-perf'
    documents = []
    for node in range(3):
        for local in range(count):
            identity = node * count + local
            documents.append({'node': node, 'sequence': local + 1,
                'key': f'{index}:doc-{3 * count - identity:06}:{{{tags[node]}}}',
                'group': 'keep', 'points': [model.point(identity, 0, dim)]})
    queries = []
    for ordinal in range(8):
        spec = {'name': f'query-{ordinal}', 'k': case['k'], 'radius': None,
                'query': model.signs(100_000 + ordinal, dim), 'filter': 'all', 'page': [0, case['k']]}
        oracle = routing.expected_flat(documents, spec)
        queries.append({'spec': spec, 'request_hex': old.encoded(routing.command(index, spec)),
                        'oracle': oracle, 'expected_frame': expected_frame(oracle['response'])})
    return {'case': case, 'index': index, 'documents': documents, 'queries': queries,
            'oracle_basis': 'integer disagreement count; exact dyadic cosine; old local distance/sequence/key '
                            'prefix followed by global distance/key merge',
            'protocol': 2, 'timed_coordinators': '0,1,2 round robin; query cycle length 8'}


def histogram_add(bins, elapsed):
    # Same bounded bin geometry as the unchanged service driver and run.py.
    require(0 <= elapsed < 1 << 64, 'Latency outside unsigned 64-bit histogram range')
    shift = max(0, elapsed.bit_length() - 11)
    index = shift * 1024 + (elapsed >> shift)
    require(index < len(bins), 'Histogram index overflow')
    bins[index] += 1


def histogram_result(bins, operations, elapsed, observer):
    require(operations > 0 and sum(bins) == operations, 'Missing latency samples')
    raw = [[index, count] for index, count in enumerate(bins) if count]
    rank = (operations * 99 + 99) // 100
    for index, count in raw:
        rank -= count
        if rank <= 0:
            shift = max(0, index // 1024 - 1)
            lower = (index - shift * 1024) << shift
            upper = lower | ((1 << shift) - 1)
            break
    measured = {'operations': operations, 'elapsed_ns': elapsed, 'p99_ns': upper,
                'p99_ns_lower': lower, 'histogram': raw, 'all_replies_verified': True,
                'latency_scope': 'request encoding + socket round trip + typed RESP parsing + full frame equality'}
    require(observer.measurement_metrics(measured) == (operations, lower, upper),
            'Unchanged histogram parser rejected the new measurement')
    return measured


def snapshot(observer, nodes):
    started = time.monotonic_ns()
    result = {'servers': [observer.process(node['pid']) for node in nodes],
              'client': observer.process(os.getpid()), 'started_ns': started}
    result['finished_ns'] = time.monotonic_ns()
    return result


def resource_metrics(before, after, operations):
    ticks_per_second = os.sysconf('SC_CLK_TCK')
    require(ticks_per_second > 0, 'Missing Linux CPU tick frequency')
    tick_ns = 1_000_000_000 / ticks_per_second

    def one(left, right, label):
        require(left['starttime_ticks'] == right['starttime_ticks'], 'Process identity changed: ' + label)
        delta = right['cpu_ticks'] - left['cpu_ticks']
        require(delta >= 0 and right['VmRSS'] > 0 and right['Pss'] > 0, 'Invalid process counters: ' + label)
        return {'scope': label, 'cpu_delta_ticks': delta, 'cpu_ns_per_op': delta * tick_ns / operations,
                'cpu_two_sample_resolution_ns_per_op': 2 * tick_ns / operations,
                'rss_kib': right['VmRSS'], 'pss_kib': right['Pss'],
                'rss_before_kib': left['VmRSS'], 'pss_before_kib': left['Pss']}

    servers = [one(a, b, f'primary-{i}') for i, (a, b) in
               enumerate(zip(before['servers'], after['servers'], strict=True))]
    require(len(servers) == 3, 'Expected resource counters for all three primaries')
    client = one(before['client'], after['client'], 'Python client including exact response validation')
    server_cpu = sum(row['cpu_ns_per_op'] for row in servers)
    require(server_cpu > 0 and client['cpu_ns_per_op'] > 0, 'Zero CPU aggregate; preserve and reject measurement')
    return {'servers': servers, 'client': client, 'cpu_tick_ns': tick_ns,
            'cpu_scope': 'sum of three owned primary processes, including cluster maintenance',
            'cpu_delta_ticks': sum(row['cpu_delta_ticks'] for row in servers),
            'cpu_ns_per_op': server_cpu,
            'cpu_two_sample_resolution_ns_per_op': 6 * tick_ns / operations,
            'client_cpu_ns_per_op': client['cpu_ns_per_op'],
            'combined_cpu_ns_per_op': server_cpu + client['cpu_ns_per_op'],
            'combined_two_sample_resolution_ns_per_op': 8 * tick_ns / operations,
            'rss_kib': sum(row['rss_kib'] for row in servers),
            'pss_kib': sum(row['pss_kib'] for row in servers),
            'client_rss_kib': client['rss_kib'], 'client_pss_kib': client['pss_kib'],
            'combined_rss_kib': sum(row['rss_kib'] for row in servers) + client['rss_kib'],
            'combined_pss_kib': sum(row['pss_kib'] for row in servers) + client['pss_kib'],
            'memory_scope': 'before/after resident snapshots, not peak; RSS sums double count shared pages',
            'snapshots': {'before': before, 'after': after}}


def child_window(args):
    common, observer, _model, _routing, old = dependencies(HERE)
    plan_bytes = args.plan.read_bytes()
    require(hashlib.sha256(plan_bytes).hexdigest() == args.plan_sha, 'Window plan differs from the frozen fixture')
    plan = json.loads(plan_bytes)
    args.output.mkdir(parents=True, exist_ok=False)
    trace = old.Trace(args.output / 'setup.jsonl')
    identity = old.elf_identity(args.binary.resolve())
    require(identity['sha256'] == args.binary_sha, 'Window binary differs from frozen build')
    report = {'case': plan['case'], 'role': args.role, 'repetition': args.repetition,
              'mode': args.mode, 'protocol': 2, 'binary': identity, 'nodes': [],
              'plan': common.receipt(args.plan), 'started_at': old.now(), 'complete': False,
              'cross_node_bytes': {'observed': False, 'value': None,
                  'reason': 'Frozen observer has no peer-only byte counter; namespace network totals '
                            'cannot distinguish peer RPC, client traffic and cluster gossip.'}}
    completed = False
    try:
        with ExitStack() as stack:
            ports, clients = old.free_ports(6), []
            for node in range(3):
                old.start_node(stack, trace, args.output / str(node), args.binary.resolve(), args.binary_sha,
                               ports[node * 2], ports[node * 2 + 1], 'memory', node, report)
                client = old.ObservedConnection(ports[node * 2], 2, node, trace)
                stack.callback(client.close)
                clients.append(client)
                require(old.request(clients, node, 'initial ping', 'PING') == ['+', 'PONG'], 'PING differs')
            report['node_ids'] = old.topology(clients, ports)
            index, dim = plan['index'], plan['case']['dimension']
            schema = ['FT.CREATE', index, 'ON', 'HASH', 'PREFIX', 1, index + ':', 'SKIPINITIALSCAN',
                      'SCHEMA', 'v', 'VECTOR', 'FLAT', 6, 'TYPE', 'FLOAT32', 'DIM', dim,
                      'DISTANCE_METRIC', 'COSINE']
            old.ok(old.request(clients, 0, 'create fixed cosine index', *schema))
            for node in range(3):
                listing = old.plain(old.request(clients, node, 'index catalog', 'FT._LIST'))
                require(isinstance(listing, list) and index in listing, 'Index missing from a primary')
            # The unchanged wire parser is used directly after topology setup;
            # no per-query JSON tracing or disk I/O enters a timed interval.
            raw_clients = []
            for node in range(3):
                client = old.Connection(ports[node * 2], 2)
                stack.callback(client.close)
                raw_clients.append(client)
            for ordinal, doc in enumerate(plan['documents']):
                response = raw_clients[doc['node']].request('HSET', doc['key'], 'v',
                    struct.pack('<' + 'f' * dim, *doc['points'][0]))
                if response != [':', '1']:
                    report['failed_seed'] = {'ordinal': ordinal, 'key': doc['key'], 'response': response}
                    raise ValueError('Seed did not create exactly one vector field')
            report['seed_count'] = len(plan['documents'])
            trace.emit(event='seed_complete', documents=report['seed_count'])
            for node in range(3):
                old.wait_for(lambda node=node: old.total(old.request(clients, node, 'global index ready',
                    'FT.SEARCH', index, '*', 'NOCONTENT', 'LIMIT', 0, 0)) == report['seed_count'])
            queries = [(tuple(bytes.fromhex(arg) for arg in row['request_hex']), row['expected_frame'])
                       for row in plan['queries']]
            require(len(queries) == 8, 'Fixed query cycle changed')
            # Every source/case preflight proves every query at every coordinator.
            # Timed clusters do the identical finite check and one extra warm cycle.
            for node in range(3):
                for ordinal, (query, expected) in enumerate(queries):
                    response = old.request(clients, node, f'preflight query {ordinal}', *query)
                    require(response == expected, 'Exact complete preflight response differs')
                    require(old.decode_search(response, 2) == plan['queries'][ordinal]['oracle']['response'],
                            'Independent routing/metric oracle differs')
            report['preflight_queries_verified'] = 24
            if args.mode == 'timed':
                for ordinal in range(24):
                    query, expected = queries[ordinal % 8]
                    require(raw_clients[ordinal % 3].request(*query) == expected, 'Warm response differs')
                bins = [0] * (64 * 1024)
                counts = [0, 0, 0]
                operations = 0
                report['host_cpu_before'] = observer.host_cpu()
                before = snapshot(observer, report['nodes'])
                started = time.monotonic_ns()
                deadline = started + MILLISECONDS * 1_000_000
                while time.monotonic_ns() < deadline:
                    node, query_index = operations % 3, operations % 8
                    query, expected = queries[query_index]
                    one = time.monotonic_ns()
                    actual = raw_clients[node].request(*query)
                    if actual != expected:
                        report['failed_query'] = {'ordinal': operations, 'node': node, 'query_index': query_index,
                                                  'actual': actual, 'expected': expected}
                        raise ValueError('Timed complete response differs; entire panel invalid')
                    histogram_add(bins, time.monotonic_ns() - one)
                    counts[node] += 1
                    operations += 1
                finished = time.monotonic_ns()
                after = snapshot(observer, report['nodes'])
                report['host_cpu_after'] = observer.host_cpu()
                measured = histogram_result(bins, operations, finished - started, observer)
                require(measured['elapsed_ns'] >= MILLISECONDS * 1_000_000, 'Window ended before fixed duration')
                report.update(measured=measured, ops_per_second=operations * 1_000_000_000 / measured['elapsed_ns'],
                              p99_ns=measured['p99_ns'], p99_ns_lower=measured['p99_ns_lower'],
                              measurement_started_ns=started, measurement_finished_ns=finished,
                              queries_per_coordinator=counts, **resource_metrics(before, after, operations))
            completed = True
        # ExitStack has joined all owned primaries before this result is accepted.
        require(all('exit_code' in node and not node['exited_before_cleanup'] for node in report['nodes']),
                'Primary exited unexpectedly or cleanup did not join it')
        report.update(complete=completed, verified=True, children_exit_confirmed=True)
    except BaseException as error:
        report['error'] = {'type': type(error).__name__, 'message': str(error), 'traceback': traceback.format_exc()}
    finally:
        report['finished_at'] = old.now()
        trace.close()
        report['setup_trace'] = common.receipt(args.output / 'setup.jsonl')
        common.save(args.output / 'result.json', report)
    return 0 if report.get('complete') and report.get('verified') and report.get('children_exit_confirmed') else 1


def paired_summary(common, rows, labels, roles, aa):
    result = common.paired_summary(rows, labels, roles, PAIRS, aa=aa)
    result['scope'] = 'three-primary memory-mode Hash cosine, RESP2, one sequential validating Python client'
    for case in result['cases']:
        selected = [row for row in rows if row['case']['label'] == case['label']]
        counts = {role: [row['measured']['operations'] for row in selected if row['role'] == role] for role in roles}
        case.update(p99_sample_counts=counts, p99_sample_floor=P99_SAMPLE_FLOOR,
                    p99_sample_floor_met=all(n >= P99_SAMPLE_FLOOR for group in counts.values() for n in group))
        case['p99_interpretation'] = ('Descriptive sample P99; floor is not a confidence guarantee'
            if case['p99_sample_floor_met'] else 'Below fixed sample floor; no stable tail-improvement claim')
        components = []
        for repetition in range(PAIRS):
            pair = {row['role']: row for row in selected if row['repetition'] == repetition}
            require(set(pair) == set(roles), 'Combined CPU pair is incomplete')
            totals = [pair[role]['combined_cpu_ns_per_op'] for role in roles]
            require(all(math.isfinite(value) and value > 0 for value in totals), 'Invalid combined CPU')
            components.append({'repetition': repetition, 'ratio': totals[1] / totals[0],
                               'costs': {role: {key: pair[role][key] for key in
                                   ('servers', 'client', 'combined_cpu_ns_per_op',
                                    'combined_two_sample_resolution_ns_per_op', 'combined_rss_kib',
                                    'combined_pss_kib')} for role in roles}})
        median = statistics.median(pair['ratio'] for pair in components)
        case['combined_cpu'] = {'pairs': components, 'median_ratio': median}
        if aa:
            passed = 0.95 <= median <= 1.05
            case['gates']['combined_cpu_ns_per_op'] = {'median_ratio': median,
                'inclusive_bounds': [0.95, 1.05], 'passed': passed}
            case['passed'] &= passed
            result['passed'] &= passed
    return result


def make_study(common, bootstrap, args, harness, records, plans):
    labels = [case['label'] for case in CASES]

    class ClusterStudy(common.Study):
        def build(self, name):
            binary = super().build(name)
            self.report.setdefault('actual_product_profiles', {})[name] = bootstrap.verify_product_build(
                common, self.output, name, self.rustc)
            self.checkpoint()
            return binary

        def window(self, name, role, binary, case, repetition, mode):
            output = self.output / 'runs' / name
            expected_plan = plans[case['label']]
            require(common.receipt(expected_plan['path']) == expected_plan, 'Frozen plan changed before window')
            stage = {'name': name, 'case': case['label'], 'role': role, 'repetition': repetition,
                     'mode': mode, 'started_at': common.now(), 'complete': False}
            self.report['stages'].append(stage)
            self.checkpoint()
            self.commands.run(name, [sys.executable, harness / 'cosine_cluster_perf.py', 'window',
                '--binary', binary['server'], '--binary-sha', self.frozen_hashes[binary['server']],
                '--plan', expected_plan['path'], '--plan-sha', expected_plan['sha256'],
                '--output', output, '--role', role,
                '--repetition', str(repetition), '--mode', mode], self.output, 75)
            row = json.loads((output / 'result.json').read_text())
            require(row.get('complete') is True and row.get('verified') is True
                    and row.get('children_exit_confirmed') is True and 'error' not in row,
                    'Incomplete/unverified cluster or cleanup; entire study stops')
            require(row['case'] == case and row['role'] == role and row['repetition'] == repetition
                    and row['mode'] == mode and row['preflight_queries_verified'] == 24,
                    'Window identity or preflight differs from declaration')
            require(row['plan'] == expected_plan and common.receipt(expected_plan['path']) == expected_plan,
                    'Plan receipt changed during the window')
            stage.update(complete=True, finished_at=common.now(), result=common.receipt(output / 'result.json'))
            self.checkpoint()
            return row

        def panel(self, name, roles, gate):
            config = {'roles': roles, 'cases': list(CASES)}
            schedule = common.expected_schedule(config, PAIRS)
            directory = self.output / 'runs' / name
            directory.mkdir()
            common.save(directory / 'schedule.json', schedule)
            rows = []
            for ordinal, step in enumerate(schedule):
                row = self.window(f'{name}-{ordinal:02}-{step["case"]["label"]}-{step["role"]}',
                    step['role'], roles[step['role']], step['case'], step['repetition'], 'timed')
                row['ordinal'] = ordinal
                rows.append(row)
                with (directory / 'runs.jsonl').open('a') as out:
                    out.write(json.dumps(row, allow_nan=False) + '\n')
            require(len(rows) == 16, 'Incomplete fixed panel')
            summary = paired_summary(common, rows, labels, list(roles), gate)
            common.save(directory / 'paired-summary.json', summary)
            self.report[name] = common.receipt(directory / 'paired-summary.json')
            self.checkpoint()
            require(summary['passed'], 'Original A/A metric or combined CPU gate failed; preserve all rows; no A/B or retry')

        def execute(self):
            self.toolchain()
            baseline = self.build('baseline')
            candidate = self.build('cosine')
            bootstrap.check_fence(records)
            require(self.commands.remaining() >= 1500, 'Less than declared reserve before both-source preflight')
            for role, binary in (('baseline', baseline), ('cosine', candidate)):
                for case in CASES:
                    self.window(f'preflight-{role}-{case["label"]}', role, binary, case, 0, 'preflight')
            bootstrap.check_fence(records)
            require(self.commands.remaining() >= 1200, 'Less than declared reserve before A/A; no timed execution')
            self.panel('cluster-aa', {'baseline_a': baseline, 'baseline_b': baseline}, True)
            bootstrap.check_fence(records)
            require(self.commands.remaining() >= 600, 'Less than declared reserve before A/B; no continuation')
            self.panel('cluster-ab', {'baseline': baseline, 'cosine': candidate}, False)
            bootstrap.check_fence(records)
            self.report.update(status='completed', performance_acceptance=None,
                               nominal_timed_seconds=160, fresh_clusters_completed=36)
            return True

    return ClusterStudy(args, args.output, harness, {}, {}, [], [],
                        refs=copy.deepcopy(REFS), driver_names=('service',))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--cosine-harness', type=Path, default=HERE,
                        help='Sibling cosine study and pinned helper bundle; defaults to this script directory')
    parser.add_argument('--frozen-helpers', type=Path)
    parser.add_argument('--cargo')
    parser.add_argument('--rustc')
    parser.add_argument('--remote', default='origin')
    parser.add_argument('--semantic-gate', type=Path)
    parser.add_argument('--plan-only', action='store_true')
    args = parser.parse_args()
    args.started_monotonic = time.monotonic()
    args.repo, args.output = args.repo.resolve(), args.output.resolve()
    args.budget_seconds, args.build_timeout, args.link_timeout = 3120, 660, 180
    args.run_timeout, args.candidate = 75, 'cosine'
    require(sys.platform == 'linux' and not args.output.is_relative_to(args.repo),
            'Requires Linux and a fresh output outside the repository')
    args.output.mkdir(parents=True, exist_ok=False)
    report = {'status': 'preparing', 'plan_only': args.plan_only}
    study = common = None
    try:
        bootstrap = load('cluster_perf_bootstrap', args.cosine_harness.resolve() / 'cosine_study.py')
        require(bootstrap.REFS == REFS, 'Sibling study source pair changed')
        harness, records = bootstrap.freeze(args)
        for name in ('cosine_cluster_perf.py', 'README-cluster-perf.md', 'cosine_cluster_perf_checks.py'):
            source, target = HERE / name, harness / name
            shutil.copyfile(source, target)
            target.chmod(0o444)
            records.append({'source_path': str(source), 'path': str(target), 'sha256': bootstrap.sha(target),
                            'bytes': target.stat().st_size, 'classification': 'new isolated cross-node study'})
        (args.output / 'harness-manifest.json').write_text(json.dumps(records, indent=2) + '\n')
        common, _observer, model, routing, old = dependencies(harness)
        common.save(args.output / 'declaration.json', {
            'schema': 'pr158-session-e-cosine-inplace-cluster-perf-v1', 'declared_at': common.now(),
            'refs': REFS, 'profile': common.PROFILE, 'core_features_exact': common.CORE_FEATURES,
            'incremental_comparison': 'owned-buffer coordinate preparation beyond scalar query-norm caching',
            'protocol_origin_commit': '55bae966ce097f0d35f251edc27768e65172ee9f',
            'prior_scalar_cluster_aa': 'run48795292195 failed A/A; retained as prior-source evidence, never erased or treated as this pair',
            'server_features_exact': common.SERVER_FEATURES, 'rust_version': '1.100.0', 'cases': CASES,
            'source_preflight': 'both exact sources and both cases; every query at all three coordinators before A/A',
            'aa': {'pairs': PAIRS, 'milliseconds': MILLISECONDS, 'bounds': common.AA_BOUNDS,
                   'additional_combined_cpu_bounds': [0.95, 1.05], 'failure_policy': 'stop entire panel before A/B; no retry'},
            'ab': {'pairs': PAIRS, 'milliseconds': MILLISECONDS, 'ratio': 'cosine/baseline',
                   'statistic': 'median of balanced untrimmed pair ratios', 'bias_subtraction': None},
            'nominal_timed_seconds': 160, 'fresh_clusters': 36, 'p99_sample_floor': P99_SAMPLE_FLOOR,
            'budget_seconds': {'study': 3120, 'job': 3300, 'build_each': 660, 'link_each': 180, 'window_each': 75},
            'fixed_reserve_seconds': {'before_preflight': 1500, 'before_aa': 1200, 'before_ab': 600},
            'window_ownership': 'fresh three primaries per window; parent waits for child success and all primary joins',
            'cpu_scope': 'all three server processes separately and summed; Python client separately and combined',
            'memory_scope': 'before/after RSS/PSS snapshots each process and sums; not peak memory',
            'cross_node_bytes': 'unavailable without a peer-only observer; no namespace-total attribution',
            'interpretation': 'Single validating client may limit throughput; no automatic improvement verdict; '
                              'P99 below 10000 samples cannot establish stable tail improvement',
            'unsupported_not_run': ['remote-machine network latency', 'multi-client saturation', 'durable restart',
                'JSON or HNSW cluster performance', 'other vector precision performance', 'fault or retry workloads'],
        })
        plan_directory = args.output / 'plans'
        plan_directory.mkdir()
        plans = {}
        for case in CASES:
            path = plan_directory / (case['label'] + '.json')
            common.save(path, prepare_case(case, model, routing, old))
            path.chmod(0o444)
            plans[case['label']] = common.receipt(path)
        common.save(args.output / 'plans-manifest.json', plans)
        if args.plan_only:
            common.save(args.output / 'result.json', {**report, 'status': 'planned_only',
                        'declaration': common.receipt(args.output / 'declaration.json')})
            return 0
        require(args.semantic_gate is not None, 'Exact O3 semantic gate receipt required before product execution')
        gate = json.loads(args.semantic_gate.read_text())
        require(gate.get('passed') is True and gate.get('commit') == REFS['cosine']['commit']
                and gate.get('tree') == REFS['cosine']['tree'] and gate.get('profile') == common.PROFILE
                and gate.get('core_features') == common.CORE_FEATURES and gate.get('test_mode') is True
                and set(gate.get('required_tests_ok', [])) == REQUIRED_TESTS
                and len(gate.get('required_tests_ok', [])) == 11,
                'Optimized semantic receipt differs in source, profile, features or exact tests')
        common.save(args.output / 'semantic-gate-used.json', {'receipt': common.receipt(args.semantic_gate), 'result': gate})
        study = make_study(common, bootstrap, args, harness, records, plans)
        study.checkpoint()
        return 0 if study.execute() else 1
    except BaseException as error:
        report = study.report if study else report
        report.update(status='failed', failure={'type': type(error).__name__, 'message': str(error),
                                               'traceback': traceback.format_exc()})
        (args.output / 'result.json').write_text(json.dumps(report, indent=2) + '\n')
        return 1
    finally:
        if study:
            study.report.update(finished=common.now(), host_finish=common.host())
            study.checkpoint()


if __name__ == '__main__':
    def interrupted(signum, _frame):
        raise InterruptedError(f'Received signal {signum}; preserve output and stop owned children')
    signal.signal(signal.SIGTERM, interrupted)
    signal.signal(signal.SIGINT, interrupted)
    if sys.argv[1:2] == ['window']:
        parser = argparse.ArgumentParser()
        parser.add_argument('window')
        parser.add_argument('--binary', type=Path, required=True)
        parser.add_argument('--binary-sha', required=True)
        parser.add_argument('--plan', type=Path, required=True)
        parser.add_argument('--plan-sha', required=True)
        parser.add_argument('--output', type=Path, required=True)
        parser.add_argument('--role', required=True)
        parser.add_argument('--repetition', type=int, required=True)
        parser.add_argument('--mode', choices=('preflight', 'timed'), required=True)
        raise SystemExit(child_window(parser.parse_args()))
    raise SystemExit(main())
