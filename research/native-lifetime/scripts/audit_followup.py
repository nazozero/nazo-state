#!/usr/bin/env python3
"""Recompute fixed C2 evidence without rerunning any benchmark or importing its runner."""

import csv
import hashlib
import json
import math
from pathlib import Path
import statistics
import subprocess


ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
RESULTS = ROOT / 'results/followup'


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def close(actual, expected, absolute=1e-9):
    assert math.isfinite(float(actual))
    assert math.isclose(float(actual), expected, rel_tol=1e-12, abs_tol=absolute), (actual, expected)


def triplet(values):
    return dict(median=statistics.median(values), min=min(values), max=max(values))


def source_bindings(receipt):
    frozen = {}
    current = {}
    for name, expected in receipt['source_sha256'].items():
        contents = subprocess.check_output(
            ['git', 'show', receipt['source_commit'] + ':' + name], cwd=REPO)
        frozen[name] = hashlib.sha256(contents).hexdigest() == expected
        current[name] = (REPO / name).exists() and digest(REPO / name) == expected
    assert all(frozen.values())
    return {'frozen_commit_matches': frozen, 'current_worktree_matches': current}


receipt = json.loads((RESULTS / 'receipt.json').read_text())
assert receipt['complete'] and 'failure' not in receipt
assert receipt['settings']['repeats'] == 3
assert receipt['settings']['milliseconds'] == 1000
assert digest(RESULTS / 'runs.csv') == receipt['runs_sha256']
assert digest(RESULTS / 'summary.csv') == receipt['summary_sha256']
rows = list(csv.DictReader((RESULTS / 'runs.csv').open()))
summary = list(csv.DictReader((RESULTS / 'summary.csv').open()))
assert len(receipt['runs']) == 144
assert len(rows) == receipt['raw_rows'] == 432
assert len(summary) == receipt['summary_rows'] == 144
bindings = source_bindings(receipt)
binary_checks = {}
for build, record in receipt['binaries'].items():
    binary = ROOT / 'prototype/target/release' / ('bench-' + build)
    binary_checks[build] = digest(binary) == record['sha256']
assert all(binary_checks.values())

group_keys = ['condition', 'build', 'backend', 'keys', 'payload_bytes', 'readers', 'writers',
              'query', 'write_pattern', 'mode', 'offered_writes_per_s', 'collector_policy', 'role']
groups = {}
for row in rows:
    groups.setdefault(tuple(row[k] for k in group_keys), []).append(row)
assert len(groups) == len(summary)
seen = set()
numeric_cells = empty_cells = 0
for reported in summary:
    key = tuple(reported[k] for k in group_keys)
    assert key not in seen
    seen.add(key)
    group = groups[key]
    assert len(group) == int(reported['repeats']) == 3
    assert sorted(int(row['repeat']) for row in group) == [0, 1, 2]
    for field, value in reported.items():
        if field in group_keys + ['repeats']:
            continue
        metric, aggregation = field.rsplit('_', 1)
        values = [float(row[metric]) for row in group if row[metric] != '']
        if not values:
            assert value == ''
            empty_cells += 1
            continue
        assert len(values) == len(group)
        expected = {'median': statistics.median, 'min': min, 'max': max}[aggregation](values)
        close(value, expected)
        numeric_cells += 1
assert seen == set(groups)

original_fields = list(rows[0])[6:]
strings = {'backend', 'query', 'write_pattern', 'mode', 'role', 'collector_policy'}
booleans = {'pin_ok', 'correct'}


def original_json_line(row):
    """Recover the exact benchmark stdout formatting from its decoded CSV row."""
    parts = []
    for key in original_fields:
        value = row[key]
        if key in strings:
            encoded = json.dumps(value)
        elif key in booleans:
            encoded = value.lower()
        elif key == 'ops_per_s':
            encoded = format(float(value), '.6f')
        else:
            encoded = value or 'null'
        parts.append(json.dumps(key) + ':' + encoded)
    return '{' + ','.join(parts) + '}\n'


candidate_runs = inline_runs = paced_runs = 0
minimum_samples = {'reader': [], 'writer': []}
lifecycles = []
by_condition = {}
for index, record in enumerate(receipt['runs']):
    batch = rows[index * 3:(index + 1) * 3]
    assert [row['role'] for row in batch] == ['reader', 'writer', 'collector']
    r, w, c = batch
    assert record['status'] == 0 and record['stderr'] == ''
    cmd = record['command']
    assert cmd[0] == receipt['binaries'][record['build']]['path']
    expected_backend = 'cut_release' if record['build'] == 'release' else cmd[1]
    assert [cmd[i] for i in (2, 3, 4, 5, 6, 7, 9, 10)] == [
        r[k] for k in ('keys', 'payload_bytes', 'readers', 'writers', 'query', 'mode',
                      'offered_writes_per_s', 'collector_policy')]
    assert cmd[8] == '1000'
    recovered_stdout = ''.join(original_json_line(row) for row in batch)
    assert hashlib.sha256(recovered_stdout.encode()).hexdigest() == record['stdout_sha256']
    for row in batch:
        assert row['backend'] == expected_backend
        assert row['condition'] == record['condition']
        assert int(row['repeat']) == record['repeat'] and row['build'] == record['build']
        assert row['pin_ok'] == row['correct'] == 'True'
        close(row['process_wall_s'], record['wall_s'])
        close(row['process_cpu_s'], record['cpu_s'])
        close(row['completed_writes_per_lifecycle_s'],
              int(w['operations']) * 1e9 / int(c['lifecycle_wall_ns']))
        elapsed, count = int(row['elapsed_ns']), int(row['operations'])
        close(row['ops_per_s'], count * 1e9 / elapsed if elapsed else 0, absolute=5.1e-7)
        quantiles = [int(row[k]) for k in ('p50_ns', 'p95_ns', 'p99_ns', 'p999_ns') if row[k]]
        assert (not quantiles) == (int(row['samples']) == 0)
        assert quantiles == sorted(quantiles)
        if row['role'] in minimum_samples and int(row['samples']):
            minimum_samples[row['role']].append(int(row['samples']))
    assert int(w['attempts']) == int(w['operations']) + int(w['failed'])
    # C2 uses at most one writer; no other actor changes the publication root.
    assert int(w['failed']) == 0
    assert int(r['operations']) % 64 == int(w['operations']) % 16 == 0
    if r['mode'] == 'throughput':
        assert int(r['samples']) == int(w['samples']) == 0
    else:
        assert int(w['samples']) == int(w['operations'])
        divisor = 1 if r['query'] == 'snapshot' else 64
        assert int(r['samples']) == int(r['operations']) // divisor
    phase = int(c['phase_wall_ns'])
    lifecycle = int(c['lifecycle_wall_ns'])
    assert phase >= max(int(r['elapsed_ns']), int(w['elapsed_ns']))
    assert lifecycle >= phase + int(c['domain_drop_ns'])
    assert record['wall_s'] * 1e9 >= lifecycle
    assert record['cpu_s'] > 0
    lifecycles.append(lifecycle)
    if r['backend'].startswith('cut'):
        assert int(c['reclaimed_roots']) == int(c['reclaimed_entries']) == int(w['operations'])
        assert int(c['final_pending_roots']) == 0
        assert int(c['final_pending_entries']) == int(c['keys']) - 1
        assert int(c['max_retained_entries_observed']) >= int(c['final_pending_entries'])
        candidate_runs += 1
    if r['collector_policy'] == 'inline64':
        assert int(w['writers']) == 1
        assert int(c['collector_passes']) == int(w['operations']) // 64
        inline_runs += 1
    if int(w['offered_writes_per_s']):
        assert int(w['offered_writes_per_s']) == 100000
        assert float(w['ops_per_s']) <= 100000 + 1
        paced_runs += 1
    else:
        assert int(w['pacing_skipped']) == 0
    by_condition.setdefault((r['condition'], r['backend'], r['collector_policy'], r['mode']), []).append(batch)
assert candidate_runs == 96 and inline_runs == 18 and paced_runs == 24

# Store derived quantities as per-run transformations followed by aggregation.
# Do not silently divide independently aggregated medians to obtain a new metric.
derived = []
for key, batches in sorted(by_condition.items()):
    assert len(batches) == 3
    condition, backend, policy, mode = key
    values = {
        'reader_operations_per_second': [float(r['ops_per_s']) for r, w, c in batches],
        'writer_operations_per_second': [float(w['ops_per_s']) for r, w, c in batches],
        'completed_writes_per_lifecycle_second': [float(c['completed_writes_per_lifecycle_s']) for r, w, c in batches],
        'process_cpu_seconds': [float(c['process_cpu_s']) for r, w, c in batches],
        'process_wall_seconds': [float(c['process_wall_s']) for r, w, c in batches],
        'lifecycle_milliseconds': [int(c['lifecycle_wall_ns']) / 1e6 for r, w, c in batches],
        'final_drain_milliseconds': [int(c['final_drain_ns']) / 1e6 for r, w, c in batches],
        'domain_drop_milliseconds': [int(c['domain_drop_ns']) / 1e6 for r, w, c in batches],
        'collection_milliseconds': [int(c['collector_ns']) / 1e6 for r, w, c in batches],
        'max_pending_views_observed': [int(c['max_pending_roots_observed']) for r, w, c in batches],
        'max_retained_views_observed': [int(c['max_retained_roots_observed']) for r, w, c in batches],
        'max_retained_objects_observed': [int(c['max_retained_entries_observed']) for r, w, c in batches],
        'pacing_skipped_periods': [int(w['pacing_skipped']) for r, w, c in batches],
    }
    if int(batches[0][1]['writers']):
        values['cpu_nanoseconds_per_completed_write'] = [
            float(c['process_cpu_s']) * 1e9 / int(w['operations']) for r, w, c in batches]
        values['lifecycle_nanoseconds_per_completed_write'] = [
            int(c['lifecycle_wall_ns']) / int(w['operations']) for r, w, c in batches]
        values['completion_fraction_of_writer_window_rate'] = [
            float(c['completed_writes_per_lifecycle_s']) / float(w['ops_per_s']) for r, w, c in batches]
    elif int(batches[0][0]['readers']) == 1:
        values['inverse_single_reader_rate_nanoseconds'] = [1e9 / float(r['ops_per_s']) for r, w, c in batches]
    if mode == 'latency':
        for role, position in [('reader', 0), ('writer', 1)]:
            if int(batches[0][position]['samples']):
                for quantile in ('p50', 'p95', 'p99', 'p999'):
                    values[role + '_' + quantile + '_nanoseconds'] = [int(batch[position][quantile + '_ns']) for batch in batches]
                values[role + '_samples'] = [int(batch[position]['samples']) for batch in batches]
    derived.append(dict(condition=condition, backend=backend, collector_policy=policy, mode=mode,
                        metrics={name: triplet(values) for name, values in values.items()}))

lifecycle_path = ROOT / 'results/lifecycle.json'
native = json.loads(lifecycle_path.read_text())
assert native['complete'] and native['source_commit'] == receipt['source_commit']
native_bindings = source_bindings(native)
assert digest(ROOT / 'prototype/target/release/lifecycle') == native['binary_sha256']
assert len(native['runs']) == 4
native_evidence = []
for run in native['runs']:
    assert run['status'] == 0 and run['stderr'] == ''
    phase_rows = run['rows']
    assert len(phase_rows) == 6
    backend, mode = run['command'][-2:]
    expected_live = [64, 68 if mode == 'point' else 128, 68 if mode == 'point' else 128, 64, 0, 0]
    expected_phases = ['initial', 'held_after_updates', 'touched_64MiB_pressure',
                       'released_guards', 'dropped_domain_pressure_live', 'all_released']
    for i, row in enumerate(phase_rows):
        assert row['backend'] == backend and row['mode'] == mode
        assert row['phase'] == expected_phases[i]
        assert row['created'] == (64 if i == 0 else 2112)
        assert row['created'] - row['dropped'] == row['live'] == expected_live[i]
        assert row['live_payload_bytes'] == 16384 * expected_live[i]
        assert row['rss_kib'] >= row['pss_kib'] > 0
    assert phase_rows[-1]['dropped'] == 2112
    native_evidence.append(dict(backend=backend, mode=mode, live_objects_by_phase=expected_live,
                                pressure_rss_increase_kib=phase_rows[2]['rss_kib']-phase_rows[1]['rss_kib'],
                                rss_after_all_released_kib=phase_rows[-1]['rss_kib'],
                                held_rss_kib=phase_rows[1]['rss_kib'],
                                held_pss_kib=phase_rows[1]['pss_kib']))

out = {
    'complete': True,
    'scope': 'separate recomputation by benchmark author, not second-author validation; no benchmarks rerun',
    'source_commit': receipt['source_commit'],
    'processes': len(receipt['runs']), 'raw_rows': len(rows), 'summary_rows': len(summary),
    'independently_recomputed_numeric_cells': numeric_cells,
    'verified_empty_summary_cells': empty_cells,
    'exact_stdout_hash_reconstructions': len(receipt['runs']),
    'all_affinity_semantic_checks_and_subprocesses_pass': True,
    'candidate_conservation_runs': candidate_runs,
    'inline_batch_accounting_runs': inline_runs,
    'pacing_accounting_runs': paced_runs,
    'minimum_nonempty_latency_sample_counts': {k: min(v) for k, v in minimum_samples.items()},
    'source_bindings': bindings, 'binary_checks': binary_checks,
    'binaries': receipt['binaries'],
    'receipt_sha256': digest(RESULTS / 'receipt.json'),
    'runs_sha256': digest(RESULTS / 'runs.csv'),
    'summary_sha256': digest(RESULTS / 'summary.csv'),
    'campaign_elapsed_seconds': receipt['elapsed_s'],
    'sum_process_wall_seconds': sum(run['wall_s'] for run in receipt['runs']),
    'lifecycle': {'receipt_sha256': digest(lifecycle_path), 'processes': 4, 'phase_rows': 24,
                  'source_bindings': native_bindings, 'binary_sha256': native['binary_sha256'],
                  'evidence': native_evidence},
    'derived_results': derived,
    'limits': [
        'Raw latency samples were not retained; per-run quantile ordering and cross-run aggregation are verified, not independent quantile reconstruction.',
        'Writer samples measure service including retries/inline collection, exclude pacing wait, and are not arrival-to-completion latency.',
        'Pacer target is not achieved load; integer skipped periods omit fractional delays and do not form an exact offered-minus-completed conservation identity.',
        'Lifecycle starts before the coordinator start barrier and includes remaining setup wait, final validation and Domain drop; process CPU/wall also includes initialization and reporting.',
        'Collector times are elapsed wall time inside calls, not collector CPU; process CPU aggregates all workers and instrumentation.',
        'Observed retention maxima exclude uncut chains between scans and are not continuous native-allocation or RSS peaks.',
        'Collection placement comparison also changes batching; allocator locality is not independently isolated.',
        'Held-guard lifecycle runs use sequential publication with guards kept live; they are not an additional concurrent schedule or weak-memory proof.',
        'Lifecycle construction/destruction counters are aggregate totals, not an independent per-object identity ledger.',
        'All C2 writers are single-writer; no new multi-writer scalability conclusion is supported.',
    ],
}
(RESULTS / 'audit.json').write_text(json.dumps(out, indent=2, sort_keys=True) + '\n')
print(json.dumps({k: out[k] for k in ['complete', 'processes', 'raw_rows', 'summary_rows',
                                     'independently_recomputed_numeric_cells',
                                     'exact_stdout_hash_reconstructions', 'candidate_conservation_runs',
                                     'inline_batch_accounting_runs', 'pacing_accounting_runs']}, indent=2))
