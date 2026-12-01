#!/usr/bin/env python3
"""Reconstruct per-process counts, stop ordering, quantiles and resources."""
import argparse
import json
import math
from pathlib import Path
import statistics

PERIOD = {
    'changing_write': [1],
    'mixed20': [1, 0, 0, 0, 0],
    'mixed50': [0, 1],
    'mixed_tx': [1, 2, 0, 0],
}
ROLES = ['read', 'write', 'transaction']


def require(ok, what):
    if not ok:
        raise ValueError(what)


def near(a, b):
    return math.isclose(a, b, rel_tol=1e-12, abs_tol=1e-9)


def validate(row):
    c = row['config']
    n = row['operations']
    ws = row['workers']
    require(row['data_valid'] and n > 0 and not row['stop']['aborted'], 'failed process')
    require(c['fault_kind'] == 'none' and c['stop_mode'] == 'keep-callers', 'unexpected mode')
    require(len(ws) == c['threads'] and sorted(w['worker_id'] for w in ws) == list(range(c['threads'])), 'worker set')
    require(sorted(w['threshold_ordinal'] for w in ws) == list(range(1, c['threads'] + 1)), 'threshold ordinals')
    stop = row['stop']['common_stop_ns']
    require(stop is not None and row['stop']['thresholds_reached'] == c['threads'], 'missing common stop')
    totals = [0, 0, 0]
    period = PERIOD[c['work']]
    for w in ws:
        require(w['error'] is None and w['actual_operations'] >= c['operations_per_thread'], 'worker short quota')
        require(0 <= w['start_ns'] <= w['threshold_ns'] <= stop <= w['stop_observed_ns'] <= w['end_ns'] <= row['cpu_window_wall_ns'], 'worker stop order')
        full, remainder = divmod(w['actual_operations'], len(period))
        expected = [full * period.count(k) + sum(period[(i + w['worker_id']) % len(period)] == k for i in range(remainder)) for k in range(3)]
        require(w['roles'] == expected and sum(expected) == w['actual_operations'], 'per-worker role counts')
        totals = [a + b for a, b in zip(totals, expected)]
    require(sum(totals) == n and n == sum(w['actual_operations'] for w in ws), 'total operation count')
    require(row['logical_mutations'] == totals[1] + 2 * totals[2], 'mutation ledger')
    require(row['worker_cpu_ns'] == sum(w['thread_cpu_ns'] for w in ws), 'worker CPU sum')
    require(row['process_cpu_ns'] == row['process_cpu_after_ns'] - row['process_cpu_before_ns'], 'process CPU endpoints')
    require(row['process_cpu_ns'] >= row['worker_cpu_ns'], 'process CPU under worker sum')
    require(near(row['cpu_ns_op'], row['process_cpu_ns'] / n), 'process CPU/op')
    require(near(row['worker_cpu_ns_op'], row['worker_cpu_ns'] / n), 'worker CPU/op')
    require(near(row['ops_s'], n * 1e9 / row['worker_service_wall_ns']), 'throughput window')
    require(near(row['mean_cpu_cores'], row['process_cpu_ns'] / row['cpu_window_wall_ns']), 'cores window')
    ends = [w['end_ns'] for w in ws]
    require(max(ends) == row['last_worker_end_ns'] == row['worker_service_wall_ns'] and min(ends) == row['first_worker_end_ns'], 'worker window')
    require(row['stop']['common_stop_drain_ns'] == max(ends) - stop, 'common stop drain')
    require(row['stop']['first_threshold_ns'] == min(w['threshold_ns'] for w in ws) and row['stop']['last_threshold_ns'] == max(w['threshold_ns'] for w in ws), 'threshold endpoints')
    require(row['drain_tail_ns'] == max(ends) - min(ends), 'last completion drain')
    oracle = row['oracle']
    require(oracle['live_full_payload_keys'] == oracle['recovered_full_payload_keys'] == c['keys'] and oracle['clean_reopen'] and oracle['exact_version_counters'] and not oracle['sigkill'], 'full-value/reopen oracle')
    require(oracle['logical_mutation_count'] == row['logical_mutations'], 'oracle ledger')
    bounds = row['memory_samples_bounds_ns']
    samples = row['memory_samples']
    require(len(bounds) == len(samples) == row['memory_sample_count'] >= 2, 'memory sample count')
    require(all([s['start_ns'], s['end_ns']] == b for s, b in zip(samples, bounds)), 'memory time pairs')
    require(all(0 <= a <= b <= row['cpu_window_wall_ns'] for a, b in bounds) and all(bounds[i][1] <= bounds[i + 1][0] for i in range(len(bounds) - 1)), 'memory sample ordering')
    require(bounds[-1][0] >= max(ends), 'final memory sample before joins')
    require(row['memory_max_interval_ns'] == max(bounds[i + 1][0] - bounds[i][0] for i in range(len(bounds) - 1)), 'memory gap')
    for k in ('rss_kib', 'pss_kib'):
        values = [s[k] for s in samples if s[k] is not None]
        require(row['sampled_peak'][k] == (max(values) if values else None) and row['memory_after'][k] == samples[-1][k], 'memory maximum/endpoints')
    eligible = 0
    for i, name in enumerate(ROLES):
        role = row['roles'][name]
        require(role['operations'] == totals[i], 'role total')
        for boundary in ('request', 'api'):
            h = role[boundary]
            count = role['operations'] if c['pass'] == 'latency' else 0
            require(h['samples'] == count == sum(b[1] for b in h['buckets']), 'histogram population')
            require(h['p999_min_samples'] == 100000, 'P99.9 gate')
            require(all(b[1] > 0 for b in h['buckets']) and all(h['buckets'][j][0] < h['buckets'][j + 1][0] for j in range(len(h['buckets']) - 1)), 'histogram bins')
            for label, q in (('p95_ns', .95), ('p99_ns', .99), ('p999_ns', .999)):
                if count == 0 or (label == 'p999_ns' and count < 100000):
                    require(h[label] is None, 'unqualified quantile')
                else:
                    rank = math.ceil(q * count)
                    seen = 0
                    for upper, observations in h['buckets']:
                        seen += observations
                        if seen >= rank:
                            require(h[label] == upper, 'wrong quantile rank')
                            break
            eligible += count >= 100000
    return dict(passed=True, operations=n, memory_samples=len(samples), qualified_populations=eligible)


def metric(row, name):
    value = row
    for part in name.split('.'):
        value = value[part]
    return value


def summarize(rows):
    pairs = []
    metrics = ['ops_s', 'cpu_ns_op', 'worker_cpu_ns_op']
    metrics += [f'{where}.{name}' for where in ('sampled_peak', 'memory_before', 'memory_after') for name in ('rss_kib', 'pss_kib')]
    metrics += [f'roles.{role}.{boundary}.{q}' for role in ROLES for boundary in ('request', 'api') for q in ('p95_ns', 'p99_ns', 'p999_ns')]
    cells = sorted({tuple(r[k] for k in ('work', 'threads', 'payload', 'pass')) for r in rows})
    for cell in cells:
        selected = [r for r in rows if tuple(r[k] for k in ('work', 'threads', 'payload', 'pass')) == cell]
        by = {(r['rep'], r['engine']): r for r in selected}
        require(len(by) == len(selected), 'duplicate process identity')
        for num, den in (('nazo_parallel', 'nazo'), ('nazo_parallel', 'kevy'), ('nazo', 'kevy')):
            numerator = {rep for rep, engine in by if engine == num}
            denominator = {rep for rep, engine in by if engine == den}
            if not numerator or not denominator:
                continue
            require(numerator == denominator, 'unpaired repetitions')
            summaries = {}
            for name in metrics:
                values = []
                missing = []
                reps = []
                for rep in sorted(numerator):
                    a, b = metric(by[rep, num], name), metric(by[rep, den], name)
                    if a is None or b is None or b <= 0:
                        missing.append(rep)
                    else:
                        values.append(a / b)
                        reps.append(rep)
                summaries[name] = dict(repetitions=reps, per_rep=values, missing_repetitions=missing,
                    median=statistics.median(values) if values else None, minimum=min(values) if values else None,
                    maximum=max(values) if values else None, favorable=sum(x > 1 if name == 'ops_s' else x < 1 for x in values))
            pairs.append(dict(zip(('work', 'threads', 'payload', 'pass'), cell)) |
                         dict(ratio=num + '/' + den, metrics=summaries))
    return pairs


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('directory', type=Path)
    args = ap.parse_args()
    rows = [json.loads(x) for x in (args.directory / 'rows.jsonl').read_text().splitlines()]
    plan = json.loads((args.directory / 'plan.json').read_text())['specs']
    require(len(rows) == len(plan), 'incomplete plan')
    reviews = []
    for row, spec in zip(rows, plan):
        require(all(row[k] == v for k, v in spec.items()), 'process differs from plan')
        rec = json.loads((args.directory / (row['id'] + '.json')).read_text())
        raw = json.loads(rec['stdout'])
        require(rec['returncode'] == 0 and all(row[k] == v for k, v in raw.items()), 'receipt differs from row')
        reviews.append(dict(id=row['id'], **validate(row)))
    (args.directory / 'verification.json').write_text(json.dumps(reviews, indent=2) + '\n')
    (args.directory / 'pairs.json').write_text(json.dumps(summarize(rows), indent=2) + '\n')
    print(json.dumps(dict(passed=True, processes=len(rows), operations=sum(r['operations'] for r in reviews), qualified_populations=sum(r['qualified_populations'] for r in reviews))))


if __name__ == '__main__':
    main()
