#!/usr/bin/env python3
"""Non-author audit of both completed C2 external matrices; never runs an engine.

Run after all timing has ended. --replay builds a small independent Rust input
oracle and shares each prediction across engines and all four workloads.
Without --replay, semantic evidence is explicitly limited to the embedded
shadow, complete-state declarations, and cross-engine agreement.
"""
import argparse
from collections import Counter, defaultdict
import hashlib
import io
import itertools
import json
import math
from pathlib import Path
import random
import statistics
import subprocess
import tempfile
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
SOURCE_COMMIT = 'a3afa0c9bb227fd829f8ea0b6c16d76f01847163'
ENGINES = {'baseline', 'box-direct', 'arena-direct', 'direct-native', 'grouped-swiss', 'kevy'}
WORKLOADS = {'read', 'mixed50', 'write', 'ttl_read'}
MASK = (1 << 64) - 1
OFFSET = 0xcbf29ce484222325
RAW_FIELDS = [
    'whole_process_wall_seconds', 'whole_process_user_cpu_seconds',
    'whole_process_system_cpu_seconds', 'process_tree_rss_peak_observed_kib',
    'process_tree_pss_peak_observed_kib', 'wait4_maxrss_kib', 'minor_faults',
    'major_faults', 'voluntary_context_switches', 'involuntary_context_switches',
    'exit_code', 'timed_out', 'initial_observed_affinity', 'resource_samples',
]


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def read_json(path):
    return json.loads(Path(path).read_text())


class Audit:
    def __init__(self):
        self.checks = Counter()
        self.failures = []

    def need(self, condition, kind, where):
        self.checks[kind] += 1
        if not condition:
            self.failures.append(f'{kind}: {where}')

    def equal(self, actual, expected, kind, where):
        self.need(actual == expected, kind, where)

    def close(self, actual, expected, kind, where):
        self.need(isinstance(actual, (int, float)) and math.isfinite(actual)
                  and math.isclose(actual, expected, rel_tol=1e-11, abs_tol=1e-9), kind, where)

    def nonnegative(self, value, kind, where, integer=False):
        self.need(type(value) in ((int,) if integer else (int, float))
                  and math.isfinite(value) and value >= 0, kind, where)


def manifest_options(manifest):
    parser = argparse.ArgumentParser(add_help=False)
    for name in ['output', 'scratch', 'cargo-home']:
        parser.add_argument('--' + name, required=True)
    for name, default in [('cpus', '0,1,2,3'), ('threads', '1,4'),
                          ('engines', 'baseline,box-direct,arena-direct,direct-native,grouped-swiss,kevy'),
                          ('workloads', 'read,mixed50,write,ttl_read'), ('distributions', 'uniform,hot')]:
        parser.add_argument('--' + name, default=default)
    for name, default in [('hot-keys', 64), ('ops', 3_000_000), ('warmup-ops', 20_000),
                          ('repetitions', 3), ('keys', 65536), ('shards', 16),
                          ('payload', 64), ('seed', 20261129)]:
        parser.add_argument('--' + name, type=int, default=default)
    parser.add_argument('--latency', action='store_true')
    return parser.parse_args(manifest['argv'][1:])


def expected_order(options):
    result = []
    cpus = [int(x) for x in options.cpus.split(',')]
    for repetition in range(options.repetitions):
        cases = [dict(repetition=repetition, engine=e, threads=int(t), workload=w,
                      distribution=d, ops_per_worker=options.ops,
                      logical_cpu_mask=cpus[:int(t)])
                 for e, t, w, d in itertools.product(options.engines.split(','),
                     options.threads.split(','), options.workloads.split(','),
                     options.distributions.split(','))]
        random.Random(options.seed + repetition).shuffle(cases)
        result.extend(cases)
    return result


def committed_hashes(repo, revision, paths):
    queries = ''.join(f'{revision}:{path}\n' for path in paths).encode()
    result = subprocess.run(['git', 'cat-file', '--batch'], cwd=repo, input=queries,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True)
    stream = io.BytesIO(result.stdout)
    found = {}
    for path in paths:
        header = stream.readline().decode().strip().split()
        if len(header) != 3 or header[1] != 'blob':
            raise ValueError(f'not a committed source blob: {revision}:{path}')
        contents = stream.read(int(header[2]))
        if stream.read(1) != b'\n':
            raise ValueError('unexpected git cat-file framing')
        found[path] = hashlib.sha256(contents).hexdigest()
    return found


def expected_source_paths(repo, revision):
    tree = subprocess.check_output(['git', 'ls-tree', '-rz', '--name-only', revision], cwd=repo)
    roots = ['src/', 'benchmarks/src/', 'research/round5-integrated/prototype/',
             'research/round5-integrated/arena/', 'research/issue42-paid-location/direct-native/',
             'research/issue42-paid-location/grouped-swiss/', 'research/issue42-paid-location/hardware/external/']
    paths = {'Cargo.toml', 'Cargo.lock', 'research/issue42-paid-location/hardware/external_matrix.py',
             'research/round5-integrated/hardware/run_observed.py',
             'research/issue42-paid-location/hardware/C2_EXTERNAL_PLAN.md'}
    for item in tree.decode().split('\0'):
        path = Path(item)
        if any(item.startswith(root) for root in roots) and 'target' not in path.parts \
                and path.suffix in {'.rs', '.toml', '.lock'}:
            paths.add(item)
    return paths


def affinity(value):
    result = set()
    for part in value.split(','):
        if '-' in part:
            start, end = map(int, part.split('-'))
            result.update(range(start, end + 1))
        else:
            result.add(int(part))
    return result


def quantiles(audit, value, samples, where):
    if samples == 0:
        audit.equal(value, None, 'no per-operation samples', where)
        return
    audit.equal(value['samples'], samples, 'sample count', where)
    audit.equal(value['method'], 'nearest rank; no timer subtraction', 'quantile method', where)
    names = ['p50_ns', 'p95_ns', 'p99_ns']
    if samples >= 100_000:
        names.append('p999_ns')
    else:
        audit.equal(value['p999_ns'], None, 'P99.9 admission', where)
    names.append('max_ns')
    numbers = [value[x] for x in names]
    for name, number in zip(names, numbers):
        audit.nonnegative(number, 'quantile integer duration', f'{where}/{name}', integer=True)
    audit.need(numbers == sorted(numbers), 'ordered quantiles', where)


def phase(audit, actual, shadow, workers, ops, latency, workload, width, where):
    attempts = workers * ops
    audit.equal(actual['attempted_operations'], attempts, 'attempted operations', where)
    audit.equal(actual['successful_operations'], attempts, 'successful operations', where)
    audit.equal(actual['errors'], 0, 'zero operation errors', where)
    elapsed = actual['elapsed_seconds']
    audit.need(isinstance(elapsed, (int, float)) and math.isfinite(elapsed) and elapsed > 0,
               'positive phase wall time', where)
    audit.close(actual['operations_per_second'], attempts / elapsed, 'throughput arithmetic', where)
    audit.equal(actual['throughput_includes_start_finish_barriers'], True, 'barrier scope', where)
    audit.equal(len(actual['workers']), workers, 'worker count', where)
    audit.equal(len(shadow['workers']), workers, 'shadow worker count', where)
    quantiles(audit, actual['latency'], attempts if latency else 0, where)
    checksums = []
    expected_checksums = []
    for index, (row, oracle) in enumerate(zip(actual['workers'], shadow['workers'])):
        at = f'{where}/worker{index}'
        audit.equal(row['worker'], index, 'worker identity', at)
        audit.equal(oracle['worker'], index, 'shadow worker identity', at)
        audit.equal(row['attempted'], ops, 'worker operation count', at)
        audit.equal(oracle['attempted'], ops, 'shadow operation count', at)
        audit.equal(row['errors'], 0, 'worker errors', at)
        audit.equal(row['first_error'], None, 'worker first error', at)
        audit.equal(oracle['reads'] + oracle['writes'], ops, 'shadow read/write accounting', at)
        if workload in {'read', 'ttl_read'}:
            audit.equal(oracle['reads'], ops, 'read-only trace', at)
        if workload == 'write':
            audit.equal(oracle['writes'], ops, 'write-only trace', at)
        for field in ['reads', 'writes', 'expected_checksum', 'trace_digest']:
            audit.need(type(oracle[field]) is int and 0 <= oracle[field] <= MASK,
                       'shadow unsigned integer', f'{at}/{field}')
        audit.equal(row['checksum'], oracle['expected_checksum'], 'worker shadow checksum', at)
        # No wrapped sum is possible for the admitted matrix sizes.
        audit.need(width * oracle['reads'] <= oracle['expected_checksum']
                   <= (width + 510) * oracle['reads'], 'read checksum range', at)
        if ops == 0:
            audit.equal(oracle['trace_digest'], OFFSET, 'empty trace digest', at)
        audit.nonnegative(row['finish_ns'], 'worker finish duration', at, integer=True)
        audit.need(row['finish_ns'] <= elapsed * 1e9 + 2, 'worker within phase', at)
        quantiles(audit, row['latency'], ops if latency else 0, at)
        if latency:
            audit.need(row['latency']['max_ns'] <= row['finish_ns'], 'operation within worker', at)
        checksums.append(row['checksum'])
        expected_checksums.append(oracle['expected_checksum'])
    audit.equal(sum(checksums) & MASK, actual['checksum'], 'worker checksum sum', where)
    audit.equal(sum(expected_checksums) & MASK, shadow['expected_checksum'], 'shadow checksum sum', where)
    audit.equal(actual['checksum'], shadow['expected_checksum'], 'aggregate shadow checksum', where)
    if latency:
        worker_tails = [w['latency'] for w in actual['workers']]
        audit.equal(actual['latency']['max_ns'], max(q['max_ns'] for q in worker_tails),
                    'pooled maximum', where)
        for field in ['p50_ns', 'p95_ns', 'p99_ns', 'p999_ns']:
            if all(q[field] is not None for q in worker_tails):
                audit.need(min(q[field] for q in worker_tails) <= actual['latency'][field]
                           <= max(q[field] for q in worker_tails), 'pooled quantile bounds', f'{where}/{field}')
    cpu = actual['total_cpu_seconds']
    audit.nonnegative(cpu, 'phase CPU available', where)
    audit.equal(actual['client_cpu_seconds'], cpu, 'single process CPU accounting', where)
    audit.close(actual['total_mean_cpu_cores'], cpu / elapsed, 'CPU cores arithmetic', where)
    audit.equal(actual['cpu_clock'],
                'CLOCK_PROCESS_CPUTIME_ID; procfs memory endpoint bookkeeping excluded', 'CPU clock scope', where)
    before, after = actual['client_before'], actual['client_after']
    if before['cpu_seconds'] is not None and after['cpu_seconds'] is not None:
        audit.close(actual['procfs_enclosing_cpu_seconds'], after['cpu_seconds'] - before['cpu_seconds'],
                    'coarse CPU arithmetic', where)
    audit.need(actual['procfs_cpu_tick_seconds'] > 0, 'procfs resolution', where)
    for metric in ['rss', 'pss']:
        audit.equal(actual[f'total_endpoint_{metric}_kib'],
                    [before[f'{metric}_kib'], after[f'{metric}_kib']], 'memory endpoint accounting', where)
    for endpoint in [before, after]:
        for name, value in endpoint.items():
            if value is not None:
                audit.nonnegative(value, 'nonnegative procfs endpoint', f'{where}/{name}')


class Replay:
    def __init__(self, binary):
        self.binary = binary
        self.cache = {}
        self.total_worker_steps = 0

    def expected(self, options, case):
        key = (options.keys, options.payload, case['threads'], options.seed + case['repetition'],
               int(case['distribution'] == 'hot'), options.hot_keys, options.ops, options.warmup_ops)
        if key not in self.cache:
            output = subprocess.check_output([str(self.binary), *map(str, key)], text=True)
            self.cache[key] = json.loads(output)
            self.total_worker_steps += case['threads'] * (options.ops + options.warmup_ops)
        return self.cache[key][case['workload']]


def check_oracle_against_author_smoke(audit, replay, repo):
    path = repo / 'research/issue42-paid-location/hardware/external-smoke-final.json'
    receipt = read_json(path)
    options = SimpleNamespace(keys=128, payload=64, seed=20261129, hot_keys=8, ops=256, warmup_ops=64)
    for case in receipt['cases']:
        expected = replay.expected(options, dict(case, repetition=0))
        shaped = dict(shadow=expected['shadow_measured'], warmup_shadow=expected['shadow_warmup'],
                      final_state=expected['final_state'])
        predicted = hashlib.sha256(json.dumps(shaped, sort_keys=True).encode()).hexdigest()
        audit.equal(predicted, case['oracle_sha256'], 'independent oracle vs author Python smoke',
                    str((case['engine'], case['threads'], case['workload'], case['distribution'])))
    return dict(path=str(path), sha256=digest(path), oracle_rows_compared=len(receipt['cases']),
                scope='compares independent expected-state predictions; does not rerun an engine')


def audit_matrix(audit, directory, is_latency, args, replay, required_engines, required_shards, shared_traces):
    manifest = read_json(directory / 'manifest.json')
    completion = read_json(directory / 'completion.json')
    rows = [json.loads(line) for line in (directory / 'runs.jsonl').read_text().splitlines()]
    options = manifest_options(manifest)
    where = str(directory)
    audit.equal(options.latency, is_latency, 'matrix mode', where)
    audit.equal(set(options.engines.split(',')), required_engines, 'complete declared engine matrix', where)
    audit.equal(options.shards, required_shards, 'declared shard control', where)
    audit.equal(set(options.workloads.split(',')), WORKLOADS, 'all four workloads', where)
    audit.equal(set(map(int, options.threads.split(','))), {1, 4}, 'worker matrix', where)
    audit.equal(set(options.distributions.split(',')), {'uniform', 'hot'}, 'distribution matrix', where)
    audit.equal(options.repetitions, 3, 'three retained repeats', where)
    audit.need(0 < options.ops <= 3_000_000 and options.warmup_ops >= 0, 'operation budget admission', where)
    audit.need(not is_latency or options.ops >= 100_000, 'tail sample admission', where)
    audit.need(options.keys >= 2 and options.payload >= 11, 'unique input admission', where)
    audit.equal(manifest['schema_version'], 2, 'manifest schema', where)
    audit.equal(manifest['compact_rows_preserve_all_runs'], True, 'retention contract', where)
    order = expected_order(options)
    audit.equal(manifest['run_order'], order, 'predetermined shuffled order', where)
    audit.equal(len(rows), len(order), 'complete matrix', where)
    audit.equal(completion['completed_runs'], len(order), 'completion row count', where)
    audit.equal(completion['runs_sha256'], digest(directory / 'runs.jsonl'), 'runs file digest', where)
    audit.equal(completion['all_bindings_unchanged'], True, 'campaign binding flag', where)
    audit.equal(completion['hardware_admission'], 'blocked', 'hardware admission scope', where)
    audit.need('exploratory' in manifest['classification'] and 'blocked' in manifest['classification'],
               'shared guest scope', where)
    audit.need('release: 1.100.0\n' in manifest['rustc'], 'exact compiler', where)
    for flag in ['+1.100.0', '--release', '--offline', '--locked']:
        audit.need(flag in manifest['build_command'], 'build admission', f'{where}/{flag}')
    actual_binary = digest(args.binary)
    audit.equal(actual_binary, manifest['binary_sha256'], 'current actual ELF binding', where)
    paths = list(manifest['sources'])
    audit.equal(set(paths), expected_source_paths(args.repo, args.source_commit),
                'complete measured source inventory', where)
    current = {path: digest(args.repo / path) for path in paths}
    audit.equal(current, manifest['sources'], 'current source binding', where)
    audit.equal(committed_hashes(args.repo, args.source_commit, paths), manifest['sources'],
                'fixed admitted source binding', where)
    audit.equal(committed_hashes(args.repo, manifest['git_head'], paths), manifest['sources'],
                'manifest committed source binding', where)
    audit.equal(manifest['pmu_receipt_sha256'],
                digest(args.repo / 'research/round5-integrated/hardware/admission.json'), 'admission receipt binding', where)
    plan_admission = None
    if required_shards != 16 or required_engines != ENGINES:
        plan_admission = read_json(directory / 'plan-admission.json')
        plan_path = 'research/issue42-paid-location/hardware/C3_BASELINE_SHARDS_PLAN.md'
        audit.equal(plan_admission['same_sources'], True, 'appended plan source admission', where)
        audit.equal(plan_admission['same_actual_elf'], True, 'appended plan ELF admission', where)
        audit.equal(plan_admission['elf_sha256'], manifest['binary_sha256'], 'appended plan actual ELF binding', where)
        audit.equal(plan_admission['plan_sha256'], digest(args.repo / plan_path), 'current appended plan binding', where)
        audit.equal(committed_hashes(args.repo, plan_admission['plan_source_commit'], [plan_path])[plan_path],
                    plan_admission['plan_sha256'], 'committed appended plan binding', where)
    matched = {}
    raw_count = 0
    summary = defaultdict(list)
    for number, (row, case) in enumerate(zip(rows, order)):
        at = f'{directory.name}/row{number}'
        audit.equal(row['order'], number, 'row order', at)
        for name, expected in case.items():
            audit.equal(row[name], expected, 'row configuration', f'{at}/{name}')
        for name in ['binary_binding_ok', 'semantic_validation_ok', 'matched_shadow_and_final_state']:
            audit.equal(row[name], True, 'collector admission flag', f'{at}/{name}')
        report = row['report']
        validation = report['validation']
        config = report['config']
        audit.equal(report['schema'], 2, 'report schema', at)
        audit.equal(report['candidate_variant'], case['engine'], 'actual engine', at)
        expected_config = dict(threads=case['threads'], workload=case['workload'],
            seed=options.seed + case['repetition'], shards=options.shards, mode='memory',
            engine='kevy' if case['engine'] == 'kevy' else 'nazo', keys=options.keys,
            payload=options.payload, hot=case['distribution'] == 'hot', hot_keys=options.hot_keys,
            pipeline=1, maintenance_ms=0, target_rate=None, sample_every=1, repetitions=1)
        for name, expected in expected_config.items():
            audit.equal(config[name], expected, 'actual configuration', f'{at}/{name}')
        audit.equal(report['ops_per_worker'], options.ops, 'measured operation budget', at)
        audit.equal(report['warmup_ops_per_worker'], options.warmup_ops, 'warmup operation budget', at)
        audit.equal(report['input_payload_bytes'], options.keys * options.payload, 'input byte accounting', at)
        audit.equal(report['timer_overhead_subtracted'], False, 'raw timing scope', at)
        for name in ['warmup_shadow_matches', 'measured_shadow_matches']:
            audit.equal(validation[name], True, 'embedded shadow admission', f'{at}/{name}')
        audit.equal(validation['measurement'], report['measurement'], 'duplicate measurement consistency', at)
        phase(audit, report['measurement'], validation['shadow_measured'], case['threads'],
              options.ops, is_latency, case['workload'], options.payload, at + '/measured')
        if options.warmup_ops:
            phase(audit, validation['warmup'], validation['shadow_warmup'], case['threads'],
                  options.warmup_ops, False, case['workload'], options.payload, at + '/warmup')
        else:
            audit.equal(validation['warmup'], None, 'zero warmup', at)
        state = {k: v for k, v in validation['final_state'].items() if k != 'validation_ns'}
        for name, expected in dict(keys_checked=options.keys, bytes_per_key=options.payload,
                                   all_bytes_equal=True, resident_len=options.keys).items():
            audit.equal(state[name], expected, 'every-key full-byte state declaration', f'{at}/{name}')
        audit.need(type(state['written_keys']) is int and 0 <= state['written_keys'] <= options.keys,
                   'written key bound', at)
        audit.need(type(state['state_digest']) is int and 0 <= state['state_digest'] <= MASK,
                   'state digest range', at)
        if case['workload'] in {'read', 'ttl_read'}:
            audit.equal(state['written_keys'], 0, 'read-only final state', at)
        for name in ['setup_ns', 'destruction_ns']:
            audit.nonnegative(validation[name], 'separate lifecycle duration', f'{at}/{name}', integer=True)
        audit.nonnegative(validation['final_state']['validation_ns'], 'separate validation duration', at, integer=True)
        group = (case['repetition'], case['threads'], case['workload'], case['distribution'])
        observed = (validation['shadow_warmup'], validation['shadow_measured'], state)
        trace_key = (options.keys, options.payload, case['threads'], options.seed + case['repetition'],
                     case['distribution'], options.hot_keys, options.ops, options.warmup_ops, case['workload'])
        if trace_key in shared_traces:
            audit.equal(observed, shared_traces[trace_key], 'cross-campaign matching trace and state', at)
        else:
            shared_traces[trace_key] = observed
        if group in matched:
            audit.equal(observed, matched[group]['observed'], 'six-engine trace and complete final state agreement', at)
        else:
            matched[group] = dict(observed=observed, engines=set())
        audit.need(case['engine'] not in matched[group]['engines'], 'one row per engine in matched group', at)
        matched[group]['engines'].add(case['engine'])
        if replay:
            prediction = replay.expected(options, case)
            for name in ['shadow_warmup', 'shadow_measured']:
                audit.equal(validation[name], prediction[name], 'independent complete trace replay', f'{at}/{name}')
            audit.equal(state, prediction['final_state'], 'independent every-key final-state prediction', at)
        resources = row['resources']
        audit.equal(resources['exit_code'], 0, 'successful process exit', at)
        audit.equal(resources['timed_out'], False, 'no process timeout', at)
        audit.need(resources['whole_process_wall_seconds'] >= report['measurement']['elapsed_seconds'],
                   'whole process encloses phase', at)
        for name, value in resources.items():
            if name not in {'timed_out', 'initial_observed_affinity'} and value is not None:
                audit.nonnegative(value, 'nonnegative process resource', f'{at}/{name}')
        if not args.compact_only:
            raw = read_json(Path(options.scratch) / f'receipt-{number:04d}.json')
            raw_count += 1
            audit.equal(raw['source_binary_binding_unchanged'], True, 'raw unchanged binding flag', at)
            audit.equal(json.loads(raw['stdout']), report, 'raw report preserved exactly', at)
            for name in ['binary_sha256_before', 'binary_sha256_after']:
                audit.equal(raw[name], manifest['binary_sha256'], 'per-run raw ELF digest', f'{at}/{name}')
            audit.equal(raw['requested_logical_cpus'], sorted(case['logical_cpu_mask']), 'requested CPU budget', at)
            if raw['initial_observed_affinity'] is not None:
                audit.equal(affinity(raw['initial_observed_affinity']), set(case['logical_cpu_mask']),
                            'observed CPU affinity', at)
            audit.equal(raw['wrapper_sha256'], manifest['sources']['research/round5-integrated/hardware/run_observed.py'],
                        'raw observer binding', at)
            for name in RAW_FIELDS:
                audit.equal(resources[name], raw[name], 'raw resources preserved exactly', f'{at}/{name}')
        measurement = report['measurement']
        derived = dict(repetition=case['repetition'], operations_per_second=measurement['operations_per_second'],
            cpu_ns_per_operation=measurement['total_cpu_seconds'] * 1e9 / measurement['successful_operations'],
            before_rss_kib=measurement['client_before']['rss_kib'], after_rss_kib=measurement['client_after']['rss_kib'],
            before_pss_kib=measurement['client_before']['pss_kib'], after_pss_kib=measurement['client_after']['pss_kib'])
        if is_latency:
            derived.update({name: measurement['latency'][name] for name in ['p95_ns', 'p99_ns', 'p999_ns', 'max_ns']})
        summary[(case['threads'], case['workload'], case['distribution'], case['engine'])].append(derived)
    for group, record in matched.items():
        audit.equal(record['engines'], required_engines, 'complete declared matched group', f'{where}/{group}')
    audit.equal(completion['matched_trace_groups'], len(matched), 'completed matched groups', where)
    summaries = []
    for (workers, work, distribution, engine), values in sorted(summary.items()):
        values.sort(key=lambda x: x['repetition'])
        audit.equal([x['repetition'] for x in values], [0, 1, 2], 'all repeats retained', str((workers, work, distribution, engine)))
        medians = {name: statistics.median(x[name] for x in values)
                   for name in values[0] if name != 'repetition' and all(x[name] is not None for x in values)}
        summaries.append(dict(threads=workers, workload=work, distribution=distribution, engine=engine,
                              shards=options.shards,
                              per_repeat=values, median_of_run_summaries=medians))
    return dict(directory=str(directory), mode='latency' if is_latency else 'throughput',
        configuration=dict(engines=sorted(required_engines), shards=options.shards, keys=options.keys,
                           payload=options.payload, ops_per_worker=options.ops, warmup_ops_per_worker=options.warmup_ops),
        manifest_sha256=digest(directory / 'manifest.json'), runs_sha256=digest(directory / 'runs.jsonl'),
        completion_sha256=digest(directory / 'completion.json'), manifest_git_head=manifest['git_head'],
        binary_sha256=manifest['binary_sha256'], sources=manifest['sources'], rows=len(rows),
        matched_groups=len(matched), raw_receipts_checked=raw_count, plan_admission=plan_admission, summaries=summaries)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--throughput', type=Path, required=True)
    parser.add_argument('--latency', type=Path, required=True)
    parser.add_argument('--additional-throughput', type=Path, action='append', default=[])
    parser.add_argument('--additional-latency', type=Path, action='append', default=[])
    parser.add_argument('--additional-engines', default='baseline')
    parser.add_argument('--additional-shards', type=int, default=256)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--repo', type=Path, default=REPO)
    parser.add_argument('--binary', type=Path, default=HERE.parent / 'hardware/external/target/release/issue42-reference-bench')
    parser.add_argument('--source-commit', default=SOURCE_COMMIT)
    parser.add_argument('--replay', action='store_true', help='compile and run independent shared Rust oracle, after timing ends')
    parser.add_argument('--compact-only', action='store_true', help='no raw scratch receipts; report reduced per-run binding evidence')
    args = parser.parse_args()
    if args.output.exists():
        raise SystemExit('refusing to replace an existing audit receipt')
    audit = Audit()
    additional_engines = set(args.additional_engines.split(','))
    audit.need(bool(additional_engines) and additional_engines <= ENGINES,
               'admitted additional engines', str(sorted(additional_engines)))
    audit.equal(len(args.additional_throughput), len(args.additional_latency),
                'paired additional matrix modes', 'additional directories')
    results = []
    shared_traces = {}
    replay_info = dict(enabled=args.replay, unique_predictions=0, independent_worker_steps=0)
    with tempfile.TemporaryDirectory(prefix='issue42-external-audit-') as scratch:
        replay = None
        if args.replay:
            helper = Path(scratch) / 'oracle'
            source = HERE / 'c2_external_oracle.rs'
            compiler = '/home/agent/.cargo/bin/rustc'
            version = subprocess.check_output([compiler, '+1.100.0', '-Vv'], text=True)
            if 'release: 1.100.0\n' not in version:
                raise SystemExit('oracle compiler must be Rust 1.100.0')
            command = [compiler, '+1.100.0', '--edition=2024', '-C', 'opt-level=3', str(source), '-o', str(helper)]
            subprocess.run(command, check=True)
            replay = Replay(helper)
            replay_info.update(source_sha256=digest(source), binary_sha256=digest(helper), rustc=version, build_command=command)
        try:
            if replay:
                replay_info['author_smoke_oracle_crosscheck'] = check_oracle_against_author_smoke(audit, replay, args.repo)
            results.append(audit_matrix(audit, args.throughput, False, args, replay, ENGINES, 16, shared_traces))
            results.append(audit_matrix(audit, args.latency, True, args, replay, ENGINES, 16, shared_traces))
            for throughput, latency in zip(args.additional_throughput, args.additional_latency):
                results.append(audit_matrix(audit, throughput, False, args, replay,
                                            additional_engines, args.additional_shards, shared_traces))
                results.append(audit_matrix(audit, latency, True, args, replay,
                                            additional_engines, args.additional_shards, shared_traces))
            for result in results[1:]:
                audit.equal(results[0]['binary_sha256'], result['binary_sha256'], 'same ELF across campaigns', result['directory'])
                audit.equal(results[0]['sources'], result['sources'], 'same source across campaigns', result['directory'])
        except (OSError, ValueError, KeyError, TypeError, ZeroDivisionError, subprocess.SubprocessError) as error:
            audit.need(False, 'audit could not complete', f'{type(error).__name__}: {error}')
        if replay:
            replay_info.update(unique_predictions=len(replay.cache), independent_worker_steps=replay.total_worker_steps)
    receipt = dict(schema=1, kind='non-author result audit; no measured-engine execution',
        checker_sha256=digest(__file__), fixed_measured_source=args.source_commit,
        all_checks_passed=not audit.failures, checks=dict(audit.checks), failures=audit.failures,
        independent_complete_trace_replay=args.replay, raw_per_run_receipts_required=not args.compact_only,
        replay=replay_info, matrices=results,
        limitations=[
            'C2 is matched 16 shards; additional baseline256 campaigns are distinct default-shard controls and remain separately named.',
            'No raw latency samples are retained: quantile order/count/bounds are checked, not independently re-sorted.',
            'Full-byte engine state was compared inside the bound executable; the audit receives its comparison result and state digest, not a memory dump.',
            'Without --replay, expected traces and nontrivial final written-key states rely on the embedded shadow and author Python smoke.',
            'With --compact-only, per-run raw ELF/resource receipts are not independently checked.',
            'Median tail fields are medians of run summaries; no samples or separate repeats are pooled.',
            'Process CPU and exploratory elapsed observations do not establish hardware instruction/cache events or physical isolation.',
        ])
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(receipt, indent=2) + '\n')
    print(json.dumps(dict(output=str(args.output), all_checks_passed=not audit.failures,
                         checks=sum(audit.checks.values()), failures=len(audit.failures), replay=replay_info)))
    raise SystemExit(0 if not audit.failures else 1)


if __name__ == '__main__':
    main()
