#!/usr/bin/env python3
"""Read-only receipt and arithmetic audit. Never compiles or runs an engine.

Default: audit the inherited/device/screen/probe evidence and the completed S1
fixed-work matrix. Additional completed run.py directories (including qualified
tail groups) can be supplied with repeated --matrix. The output is created
exclusively; an earlier audit or measurement is never overwritten.
"""
import argparse
import collections
import csv
import datetime
import hashlib
import json
import math
from pathlib import Path
import random
import statistics

ROOT = Path(__file__).resolve().parent
FILES = {}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def path(value):
    value = Path(value)
    return value if value.is_absolute() else ROOT / value


def blob(value):
    p = path(value)
    data = p.read_bytes()
    try:
        label = str(p.relative_to(ROOT))
    except ValueError:
        label = str(p)
    FILES[label] = hashlib.sha256(data).hexdigest()
    return data


def read(value):
    return json.loads(blob(value))


def rows(value):
    return [json.loads(line) for line in blob(value).splitlines()]


def near(a, b):
    return math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-9)


def summary(values):
    return dict(per_rep=values, median=statistics.median(values) if values else None,
                min=min(values) if values else None, max=max(values) if values else None,
                above_one=sum(x > 1 for x in values))


def check_summary(stored, values):
    for key, value in summary(values).items():
        if key in stored:
            require(stored[key] == value or isinstance(value, float) and near(stored[key], value),
                    f"paired summary mismatch: {key}")
    if 'valid_repetitions' in stored:
        require(stored['valid_repetitions'] == len(values), 'invalid pair population')


def audit_screen():
    folder = ROOT / 'evidence/screen-epoch-v1'
    data, plan, identity = rows(folder / 'rows.jsonl'), read(folder / 'plan.json'), read(folder / 'identity.json')
    pairs = read(folder / 'pairs.json')
    require(len(data) == len(plan) == 36, 'screen incomplete')
    for row, spec in zip(data, plan):
        require([row[k] for k in ['rep', 'threads', 'payload', 'pass', 'engine']] == spec, 'screen plan mismatch')
        receipt = read(folder / row['id'] / 'receipt.json')
        raw_bytes = blob(folder / row['id'] / 'stdout.json')
        raw = json.loads(raw_bytes)['result']
        m = raw['measurement']
        require(receipt['returncode'] == 0 and receipt['stdout_sha256'] == hashlib.sha256(raw_bytes).hexdigest(), 'screen receipt failed')
        for name in ['oracle', 'clean_reopen_oracle']:
            require(raw[name]['passed'] and raw[name]['verified_keys'] == 1024 and
                    raw[name]['kind'] == 'exact_key_and_version_full_payload', 'screen oracle failed')
        expected = dict(operations=m['operations'], ops_s=m['operations_per_second'],
                        cpu_ns_op=m['total_cpu_ns_per_operation'], rss_kib=m['total_sampled_peak']['rss_kib'],
                        pss_kib=m['total_sampled_peak']['pss_kib'], **m['latency'])
        require(all(row[k] == v for k, v in expected.items()), 'screen row differs from stdout')
        require(row['p999_ns'] is None, 'unexpected screen P99.9')
    for pair in pairs:
        by = {(r['rep'], r['engine']): r for r in data if
              (r['threads'], r['payload'], r['pass']) == (pair['threads'], pair['payload'], pair['pass_'])}
        values = [by[r, pair['numerator']][pair['metric']] / by[r, pair['denominator']][pair['metric']] for r in range(3)]
        require(pair['ratios'] == values, 'screen paired ratios differ')
        check_summary(pair, values)
    return dict(processes=36, live_and_clean_reopen_oracles_passed=36, pairs_recomputed=len(pairs),
                qualified_p999=0, identity=identity['elf'],
                candidate_baseline=[p for p in pairs if p['numerator'] == 'candidate' and p['denominator'] == 'baseline'])


def audit_sync(screen):
    folder = ROOT / 'evidence/sync-diagnostic-v1'
    data, plan, identity = read(folder / 'rows.json'), read(folder / 'plan.json'), read(folder / 'identity.json')
    require(len(data) == len(plan) == 8, 'sync diagnostic incomplete')
    require(all(identity['elfs'][k] == screen['identity'][k] for k in identity['elfs']), 'probe used different ELF')
    result = []
    for row in data:
        p = folder / f"r{row['rep']}-{row['engine']}-t{row['threads']}-s{row['payload']}"
        raw, receipt = read(p / 'stdout.json')['result'], read(p / 'receipt.json')
        require(receipt['returncode'] == 0 and raw['oracle']['passed'] and raw['clean_reopen_oracle']['passed'], 'probe failed')
        m = raw['measurement']
        events = [list(map(int, line.split())) for line in blob(p / 'events.txt').splitlines()]
        before = [e for e in events if e[1] == m['process_cpu_before_ns']]
        after = [e for e in events if e[1] == m['process_cpu_after_ns']]
        require(len(before) == len(after) == 1, 'probe CPU endpoint missing or repeated')
        delta = [b - a for a, b in zip(before[0][2:], after[0][2:])]
        require(delta[4:] == [0, 0], 'probe observed sync failure')
        count, wall = delta[0] + delta[1], delta[2] + delta[3]
        ops, window = m['operations'], m['process_cpu_wall_window_ns']
        values = dict(operations=ops, fdatasync=delta[0], fsync=delta[1], sum_sync_wall_ns=wall,
                      window_ns=window, syncs_per_operation=count / ops, mean_sync_in_flight=wall / window)
        require(all(row[k] == v for k, v in values.items()), 'probe summary differs from event deltas')
        result.append(dict(rep=row['rep'], engine=row['engine'], threads=row['threads'], payload=row['payload'],
                           **values, mean_sync_call_wall_ns=wall / count, operations_per_sync=ops / count,
                           cpu_window_ops_s=ops * 1e9 / window, instrumented_ops_s=row['instrumented_ops_s']))
    by = {(r['rep'], r['engine']): r for r in result if r['threads'] == 4}
    ratios = {k: summary([by[r, 'candidate'][k] / by[r, 'baseline'][k] for r in range(3)]) for k in
              ['syncs_per_operation', 'mean_sync_in_flight', 'mean_sync_call_wall_ns',
               'operations_per_sync', 'cpu_window_ops_s', 'instrumented_ops_s']}
    return dict(processes=8, exact_clock_endpoint_deltas_checked=8, same_screen_elfs=True,
                sync_errors=0, rows=result, four_caller_candidate_baseline_ratios=ratios)


def audit_device():
    folder = ROOT / 'evidence/device-gate'
    data, plan = rows(folder / 'rows.jsonl'), read(folder / 'plan.json')
    read(folder / 'audit.json')
    read(folder / 'environment.json')
    require(len(data) == len(plan) == 80, 'device gate incomplete')
    require(len({(r['rep'], r['workers'], r['payload'], r['mode']) for r in data}) == 80, 'duplicate device cell')
    for row in data:
        receipt = read(folder / (row['id'] + '.json'))
        raw = json.loads(receipt['stdout'])
        require(receipt['returncode'] == 0 and {k: row[k] for k in raw} == raw, 'device receipt failed')
        require(row['operations'] == row['verified_records'] == row['sync_calls'] == row['workers'] * 1024, 'device record count differs')
        require(row['p999_ns'] is None, 'unexpected device P99.9')
    comparisons = []
    for workers in [1, 4]:
        for payload in [64, 4096]:
            by = {(r['rep'], r['mode']): r for r in data if (r['workers'], r['payload']) == (workers, payload)}
            for numerator, denominator in [('same_parallel', 'same_serial'), ('split_parallel', 'split_serial'), ('split_parallel', 'same_parallel')]:
                comparisons.append(dict(workers=workers, payload=payload, ratio=numerator + '/' + denominator,
                    metrics={k: summary([by[r, numerator][k] / by[r, denominator][k] for r in range(5)])
                             for k in ['ops_s', 'cpu_ns_op', 'p95_ns', 'p99_ns', 'mean_sync_in_flight']}))
    return dict(processes=80, verified_records=sum(r['verified_records'] for r in data),
                qualified_p999=0, pairs_recomputed=comparisons)


def audit_inherited():
    folder = ROOT / 'evidence/inherited-cnb64'
    inherited = read('evidence/inherited-evidence-review.json')
    data = list(csv.DictReader(blob(folder / 'formal-durable.csv').decode().splitlines()))
    data = [r for r in data if r['engine'] in ['nazo', 'kevy'] and r['workers'] == '4' and
            r['payload'] == '4096' and r['pass_name'] == 'throughput']
    require(len(data) == 10, 'inherited durable comparison missing')
    by = {(int(r['rep']), r['engine']): r for r in data}
    engine = summary([float(by[r, 'nazo']['ops_s']) / float(by[r, 'kevy']['ops_s']) for r in range(5)])
    require(near(engine['median'], inherited['durable_w4_4096']['ops_s']['median']), 'inherited engine ratio mismatch')
    data = list(csv.DictReader(blob(folder / 'io_control.csv').decode().splitlines()))
    controls = {}
    for payload in [64, 4096]:
        by = {(int(r['rep']), r['mode']): r for r in data if int(r['payload']) == payload}
        controls[payload] = summary([float(by[r, 'parallel']['ops_s']) / float(by[r, 'serial']['ops_s']) for r in range(5)])
        require(near(controls[payload]['median'], inherited['file_controls'][str(payload)]['median']), 'inherited control ratio mismatch')
    return dict(engine_nazo_kevy_t4_s4096_throughput=engine, four_distinct_file_controls=controls)


def audit_histogram(h, expected):
    bins, size = h['buckets'], h['samples']
    require(size == expected == sum(b[1] for b in bins), 'histogram count mismatch')
    require(all(b[1] > 0 for b in bins) and all(bins[i][0] < bins[i + 1][0] for i in range(len(bins) - 1)), 'invalid histogram buckets')
    require(h['p999_min_samples'] == 100000, 'P99.9 eligibility threshold changed')
    for label, q in [('p95_ns', .95), ('p99_ns', .99), ('p999_ns', .999)]:
        if not size or label == 'p999_ns' and size < 100000:
            require(h[label] is None, f'{label} published without eligible population')
        else:
            target, total = math.ceil(q * size), 0
            for value, count in bins:
                total += count
                if total >= target:
                    require(h[label] == value, f'{label} differs from HDR bucket reconstruction')
                    break
    require(h['max_ns'] == (bins[-1][0] if size else None), 'histogram max differs')
    return size


def planned_specs(arguments):
    blocks = [dict(rep=r, work=w, threads=t, payload=s, **{'pass': p}, seed=arguments['seed'] + r)
              for r in range(arguments['repetitions']) for w in arguments['works'].split(',')
              for t in map(int, arguments['threads'].split(',')) for s in map(int, arguments['payloads'].split(','))
              for p in arguments['passes'].split(',')]
    random.Random(arguments['seed']).shuffle(blocks)
    specs = []
    for block_id, block in enumerate(blocks):
        variants = [v for v in arguments['variants'].split(',') if not (v == 'kevy' and block['work'] == 'mixed_tx')]
        if not variants:
            continue
        rotate = block['rep'] % len(variants)
        variants = variants[rotate:] + variants[:rotate]
        specs.extend(dict(**block, block=block_id, within_block=i, variant=v) for i, v in enumerate(variants))
    return specs


def audit_matrix(folder):
    folder = path(folder)
    data, plan = rows(folder / 'rows.jsonl'), read(folder / 'plan.json')
    builds, env, pairs = read(folder / 'builds.json'), read(folder / 'environment.json'), read(folder / 'pairs.json')
    a = env['arguments']
    require(plan == planned_specs(a), 'matrix plan does not match preregistered arguments')
    require(len(data) == len(plan) == len({r['id'] for r in data}), 'matrix incomplete or duplicate')
    for key in ['rustc', 'build_environment']:
        require(builds['baseline'][key] == builds['candidate'][key], 'build configurations differ')
    for name in ['Cargo.toml', 'Cargo.lock', 'main.rs']:
        key = 'research/persistence-sync-concurrency/bench/' + name
        require(builds['baseline']['source_files'][key] == builds['candidate']['source_files'][key], 'harness sources differ')
    require(builds['kevy']['binary_sha256'] == builds['baseline']['binary_sha256'], 'unexpected Kevy ELF')
    archived_runner = folder / 'run-source.py'
    runner = archived_runner if archived_runner.exists() else ROOT / 'bench/run.py'
    require(hashlib.sha256(blob(runner)).hexdigest() == env['runner_sha256'], 'measurement runner source unavailable or mismatched')
    hist_sizes, intervals, worker_count, sample_count, qualified, null_p999 = [], [], 0, 0, 0, 0
    role_counts = collections.Counter()
    drain = collections.defaultdict(list)
    common_drain = collections.defaultdict(list)
    for row, spec in zip(data, plan):
        require({k: row[k] for k in spec} == spec, 'matrix order differs from plan')
        receipt = read(folder / (row['id'] + '.json'))
        require(receipt['spec'] == spec and receipt['returncode'] == 0 and not receipt.get('incomplete', False), 'matrix process failed')
        require(receipt['binary_sha256'] == builds[row['variant']]['binary_sha256'], 'matrix ELF receipt mismatch')
        raw = json.loads(receipt['stdout'])
        require({k: row[k] for k in raw} == raw, 'matrix row differs from raw stdout')
        c, oracle, n = row['config'], row['oracle'], row['operations']
        mode = c.get('stop_mode', 'fixed')
        require(mode in ['fixed', 'keep-callers'] and mode == a.get('stop_mode', 'fixed'), 'stop mode differs')
        require(row['data_valid'] and c['operations_per_thread'] == a['operations'] and
                c.get('fault_kind', 'none') == 'none', 'matrix operation configuration differs')
        if mode == 'fixed':
            require(n == c['threads'] * c['operations_per_thread'], 'fixed operation count differs')
        else:
            require(row['pass'] == 'latency' and n >= c['threads'] * c['operations_per_thread'], 'keep-callers quota failed')
        require(oracle['clean_reopen'] and oracle['exact_version_counters'] and
                oracle['live_full_payload_keys'] == oracle['recovered_full_payload_keys'] == c['keys'] == a['keys'] and
                oracle['sigkill'] is False, 'matrix oracle failed')
        require(not Path(c['directory']).exists(), 'success receipt still has its data directory')
        require([w['worker_id'] for w in row['workers']] == list(range(c['threads'])), 'worker identities differ')
        expected = [0, 0, 0]
        period = {'changing_write': [1], 'mixed50': [0, 1], 'mixed_tx': [1, 2, 0, 0]}[c['work']]
        for worker in row['workers']:
            actual = worker.get('actual_operations', sum(worker['roles']))
            require(actual == sum(worker['roles']) and actual >= c['operations_per_thread'] and
                    (mode != 'fixed' or actual == c['operations_per_thread']), 'worker actual quota differs')
            full, remainder = divmod(actual, len(period))
            counts = [full * period.count(role) + sum(period[(i + worker['worker_id']) % len(period)] == role for i in range(remainder)) for role in range(3)]
            require(worker['roles'] == counts and 0 <= worker['start_ns'] <= worker['end_ns'] <= row['cpu_window_wall_ns'], 'worker counts or timing differ')
            expected = [x + y for x, y in zip(expected, counts)]
            worker_count += 1
        if 'stop' in row:
            stop = row['stop']
            require(not stop['aborted'] and stop['mode'] == mode and stop['thresholds_reached'] == c['threads'] and
                    stop['minimum_operations_per_worker'] == c['operations_per_thread'], 'stop protocol failed')
            require(sorted(w['threshold_ordinal'] for w in row['workers']) == list(range(1, c['threads'] + 1)), 'threshold duplicated or missing')
            require(stop['first_threshold_ns'] == min(w['threshold_ns'] for w in row['workers']) and
                    stop['last_threshold_ns'] == max(w['threshold_ns'] for w in row['workers']), 'threshold interval differs')
            for worker in row['workers']:
                require(worker['error'] is None and worker['start_ns'] <= worker['threshold_ns'] <= worker['end_ns'], 'worker error or threshold timing failure')
                if mode == 'keep-callers':
                    require(worker['threshold_ns'] <= stop['common_stop_ns'] <= worker['stop_observed_ns'] <= worker['end_ns'], 'worker exited before common stop')
                else:
                    require(worker['stop_observed_ns'] is None, 'fixed worker observed common stop')
            if mode == 'keep-callers':
                duration = row['last_worker_end_ns'] - stop['common_stop_ns']
                require(stop['common_stop_drain_ns'] == duration and near(stop['common_stop_drain_fraction'], duration / row['last_worker_end_ns']), 'common stop drain differs')
            else:
                require(stop['common_stop_ns'] is None and stop['common_stop_drain_ns'] is None, 'fixed stop marker present')
        else:
            require(mode == 'fixed', 'keep-callers stop evidence missing')
        require(sum(expected) == n and row['worker_cpu_ns'] == sum(w['thread_cpu_ns'] for w in row['workers']), 'worker CPU or operation sum differs')
        for i, role_name in enumerate(['read', 'write', 'transaction']):
            role = row['roles'][role_name]
            require(role['operations'] == expected[i], 'role count differs')
            role_counts[role_name] += role['operations']
            for boundary in ['request', 'api']:
                h = role[boundary]
                size = audit_histogram(h, role['operations'] if row['pass'] == 'latency' else 0)
                if size:
                    hist_sizes.append(size)
                qualified += size >= 100000
                null_p999 += h['p999_ns'] is None
        require(row['logical_mutations'] == oracle['logical_mutation_count'] == expected[1] + 2 * expected[2], 'mutation ledger count differs')
        require(near(row['cpu_ns_op'], row['process_cpu_ns'] / n) and near(row['worker_cpu_ns_op'], row['worker_cpu_ns'] / n), 'CPU/op arithmetic mismatch')
        require(row['process_cpu_ns'] >= row['worker_cpu_ns'] and near(row['ops_s'], n * 1e9 / row['worker_service_wall_ns']) and
                near(row['mean_cpu_cores'], row['process_cpu_ns'] / row['cpu_window_wall_ns']), 'CPU/wall arithmetic mismatch')
        ends = [w['end_ns'] for w in row['workers']]
        require(row['last_worker_end_ns'] == row['worker_service_wall_ns'] == max(ends) and row['first_worker_end_ns'] == min(ends), 'worker completion interval differs')
        require(row['drain_tail_ns'] == max(ends) - min(ends) and near(row['drain_tail_fraction'], row['drain_tail_ns'] / max(ends)) and
                row['service_end_to_cpu_end_ns'] == row['cpu_window_wall_ns'] - max(ends), 'drain accounting differs')
        bounds = row['memory_samples_bounds_ns']
        require(len(bounds) == row['memory_sample_count'] >= 2 and all(0 <= x <= y <= row['cpu_window_wall_ns'] for x, y in bounds) and
                all(bounds[i][1] <= bounds[i + 1][0] for i in range(len(bounds) - 1)), 'memory sample outside window')
        require(row['memory_first_sample_ns'] == bounds[0][0] and row['memory_last_sample_ns'] == bounds[-1][1], 'memory sample endpoints differ')
        require(row['memory_max_interval_ns'] == max(bounds[i + 1][0] - bounds[i][0] for i in range(len(bounds) - 1)), 'memory interval differs')
        require(bounds[-1][0] >= row['last_worker_end_ns'] and all(row['sampled_peak'][k] >= row['memory_after'][k] for k in ['rss_kib', 'pss_kib']), 'final memory sample/peak inconsistent')
        if 'memory_samples' in row:
            samples = row['memory_samples']
            require(len(samples) == len(bounds) and all([s['start_ns'], s['end_ns']] == b for s, b in zip(samples, bounds)), 'memory values and time bounds differ')
            for key in ['rss_kib', 'pss_kib']:
                values = [s[key] for s in samples if s[key] is not None]
                require(row['sampled_peak'][key] == (max(values) if values else None) and
                        row['memory_after'][key] == samples[-1][key], 'memory sampled maximum reconstruction failed')
        sample_count += len(bounds)
        intervals.append(row['memory_max_interval_ns'])
        if row['threads'] == 4:
            drain[row['variant']].append(dict(id=row['id'], fraction=row['drain_tail_fraction']))
            if mode == 'keep-callers':
                common_drain[row['variant']].append(dict(id=row['id'], fraction=row['stop']['common_stop_drain_fraction']))
    metrics_checked = 0
    expected_pairs = set()
    for work, threads, payload, pass_name in {(r['work'], r['threads'], r['payload'], r['pass']) for r in data}:
        available = {(r['rep'], r['variant']) for r in data if
                     (r['work'], r['threads'], r['payload'], r['pass']) == (work, threads, payload, pass_name)}
        for num, den in [('candidate', 'baseline'), ('candidate', 'kevy'), ('baseline', 'kevy')]:
            if all((rep, side) in available for rep in range(a['repetitions']) for side in [num, den]):
                expected_pairs.add((work, threads, payload, pass_name, num + '/' + den))
    actual_pairs = {(p['work'], p['threads'], p['payload'], p['pass'], p['ratio']) for p in pairs}
    require(len(actual_pairs) == len(pairs) and actual_pairs == expected_pairs, 'paired comparison omitted or repeated')
    expected_metrics = {'ops_s', 'cpu_ns_op', 'worker_cpu_ns_op', 'sampled_peak.rss_kib', 'sampled_peak.pss_kib'}
    expected_metrics.update(f'{role}.{boundary}.{quantile}' for role in ['read', 'write', 'transaction']
                            for boundary in ['request', 'api'] for quantile in ['p95_ns', 'p99_ns', 'p999_ns'])
    for pair in pairs:
        require(set(pair['metrics']) == expected_metrics, 'paired metric omitted or added without audit support')
        by = {(r['rep'], r['variant']): r for r in data if all(r[k] == pair[k] for k in ['work', 'threads', 'payload', 'pass'])}
        num, den = pair['ratio'].split('/')
        for metric, stored in pair['metrics'].items():
            def value(row):
                if metric in ['ops_s', 'cpu_ns_op', 'worker_cpu_ns_op']:
                    return row[metric]
                if metric.startswith('sampled_peak.'):
                    return row['sampled_peak'][metric.split('.')[1]]
                role, boundary, name = metric.split('.')
                return row['roles'][role][boundary][name]
            values = []
            for rep in range(a['repetitions']):
                left, right = value(by[rep, num]), value(by[rep, den])
                if left is not None and right is not None:
                    values.append(left / right)
            check_summary(stored, values)
            metrics_checked += 1
    compact = []
    for pair in pairs:
        if pair['ratio'] == 'candidate/baseline':
            names = ['ops_s', 'cpu_ns_op', 'sampled_peak.rss_kib', 'sampled_peak.pss_kib'] if pair['pass'] == 'throughput' else [k for k, v in pair['metrics'].items() if '.request.' in k and v['median'] is not None]
            compact.append({k: pair[k] for k in ['work', 'threads', 'payload', 'pass', 'ratio']} |
                           {'metrics': {k: pair['metrics'][k] for k in names}})
    return dict(directory=str(folder), processes=len(data), complete=True, blocks=len({s['block'] for s in plan}),
                stop_mode=a.get('stop_mode', 'fixed'), total_actual_operations=sum(r['operations'] for r in data),
                total_extra_operations=sum(r['operations'] - r['config']['threads'] * r['config']['operations_per_thread'] for r in data),
                raw_receipts_equal_rows=len(data), data_valid=len(data), live_and_clean_reopen_oracles_passed=len(data),
                own_data_directories_absent=len(data), workers_checked=worker_count, role_operations=dict(role_counts),
                latency_processes=sum(r['pass'] == 'latency' for r in data), histogram_populations_checked=len(data) * 6,
                active_histogram_populations=len(hist_sizes), active_hist_samples_min=min(hist_sizes) if hist_sizes else None,
                active_hist_samples_max=max(hist_sizes) if hist_sizes else None, qualified_p999=qualified, p999_null_populations=null_p999,
                hdr_bucket_counts_and_qualified_quantiles_match=True, cpu_numerators_denominators_match=True,
                memory_samples_within_recorded_cpu_window=sample_count, memory_max_interval_ns_range=[min(intervals), max(intervals)],
                memory_raw_maxima_reconstructed=sum('memory_samples' in r for r in data),
                sampled_peak_limit='All retained per-sample RSS/PSS values reconstructed; sampling can still miss inter-sample peaks.' if all('memory_samples' in r for r in data) else
                    'Legacy v1 does not retain per-sample RSS/PSS values. Sample timing and peak >= final sample checked; those maxima cannot be independently reconstructed.',
                paired_summary_count=len(pairs), paired_metrics_checked=metrics_checked, candidate_baseline_summary=compact,
                four_worker_drain={k: dict(processes=len(v), median=statistics.median(x['fraction'] for x in v),
                    min=min(v, key=lambda x: x['fraction']), max=max(v, key=lambda x: x['fraction']),
                    above_ten_percent=sum(x['fraction'] > .1 for x in v)) for k, v in drain.items()},
                four_worker_common_stop_drain={k: dict(processes=len(v), median=statistics.median(x['fraction'] for x in v),
                    min=min(v, key=lambda x: x['fraction']), max=max(v, key=lambda x: x['fraction'])) for k, v in common_drain.items()},
                builds={k: builds[k]['binary_sha256'] for k in builds}, harness_sources_match=True,
                measurement_runner_source=str(runner), measurement_runner_sha256=env['runner_sha256'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--matrix', action='append', help='completed run.py output directory; repeat for qualified-tail groups')
    parser.add_argument('--matrix-only', action='store_true', help='skip the fixed inherited/device/screen/probe cohorts')
    parser.add_argument('--out', required=True, help='new audit JSON path; never overwritten')
    args = parser.parse_args()
    output = path(args.out)
    require(not output.exists(), f'output already exists: {output}')
    report = dict(reviewed_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                  scope='Read-only arithmetic and receipt audit; no compile, engine run, or crash rerun.', invariants_failed=[])
    if not args.matrix_only:
        report['historical_cnb64'] = audit_inherited()
        report['device'] = audit_device()
        report['screen'] = audit_screen()
        report['sync_diagnostic'] = audit_sync(report['screen'])
    report['matrices'] = [audit_matrix(p) for p in (args.matrix or ['evidence/fixed-work-screen-v1'])]
    for name in ['review_results.py', 'screen.py', 'observe_sync.py', 'sync_probe.c', 'device/sync_control.c', 'device/run.py',
                 'device/RESULTS.md', 'bench/main.rs', 'bench/run.py', 'bench/tail_plan.py', 'BENCH_AUDIT.md',
                 'evidence/inherited-cnb64/environment.compact.json', 'evidence/inherited-cnb64/io_control.py',
                 'evidence/current-environment-detail.json', 'evidence/qualified-tail-1rep/tail-plan.json']:
        if (ROOT / name).exists():
            blob(name)
    report['source_sha256'] = dict(FILES)
    report['limits'] = [
        'Original CNB overlay and current ext4 are distinct environments; no power-loss/device-controller durability claim.',
        'No pooling across processes, rounds, roles, API/request boundaries, or throughput/latency passes.',
        'Fixed-work throughput includes the tail after early workers finish.',
        'Keep-callers measures all actual requests after the per-worker minimum, with caller-dependent sample weights and final in-flight drain.',
        'mixed_tx routing is not forced to distinct shards in this benchmark.',
        'The successful full-byte clean-reopen oracle reports are not an independent crash/failure rerun.',
    ]
    with output.open('x') as stream:
        json.dump(report, stream, ensure_ascii=False, indent=2)
        stream.write('\n')
    print(json.dumps({'audit': str(output), 'matrices': [{k: m[k] for k in ['directory', 'processes', 'qualified_p999', 'paired_metrics_checked']}
                                                       for m in report['matrices']], 'invariants_failed': []}, ensure_ascii=False))


if __name__ == '__main__':
    main()
