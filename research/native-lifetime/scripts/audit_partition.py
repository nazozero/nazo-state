#!/usr/bin/env python3
"""Independently audit fixed C4 native-path evidence; never rerun timings."""
import argparse
import csv
import hashlib
import json
import math
from pathlib import Path
import statistics
import subprocess


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def near(actual, expected, absolute=1e-9):
    assert math.isfinite(float(actual))
    assert math.isclose(float(actual), expected, rel_tol=1e-12, abs_tol=absolute), (actual, expected)


def triple(values):
    return {'median': statistics.median(values), 'min': min(values), 'max': max(values)}


def bind(root, receipt):
    repo = root.parents[1]
    frozen, current = {}, {}
    for name, expected in receipt['source_sha256'].items():
        source = subprocess.check_output(['git', 'show', receipt['source_commit'] + ':' + name], cwd=repo)
        frozen[name] = hashlib.sha256(source).hexdigest() == expected
        current[name] = (repo / name).exists() and sha(repo / name) == expected
    assert all(frozen.values())
    binaries = {name: sha(Path(record['path'])) == record['sha256'] for name, record in receipt['binaries'].items()}
    assert all(binaries.values())
    return {'frozen_sources': frozen, 'current_sources': current, 'binaries': binaries}


def aggregate_check(rows, summary, keys):
    groups = {}
    for row in rows:
        groups.setdefault(tuple(row[k] for k in keys), []).append(row)
    assert len(groups) == len(summary)
    seen = set()
    nonempty = empty = 0
    for row in summary:
        key = tuple(row[k] for k in keys)
        assert key not in seen
        seen.add(key)
        group = groups[key]
        assert len(group) == int(row['repeats']) == 3
        assert sorted(int(r['repeat']) for r in group) == [0, 1, 2]
        for name, value in row.items():
            if name in keys + ['repeats']:
                continue
            metric, aggregate = name.rsplit('_', 1)
            values = [float(r[metric]) for r in group if r[metric] != '']
            if not values:
                assert value == ''
                empty += 1
                continue
            assert len(values) == 3
            expected = {'median': statistics.median, 'min': min, 'max': max}[aggregate](values)
            near(value, expected)
            nonempty += 1
    assert seen == set(groups)
    return {'nonempty_numeric_cells': nonempty, 'empty_cells': empty}


def load_evidence(root, directory, expected_processes, expected_rows, expected_summary):
    folder = root / 'results' / directory
    receipt = json.loads((folder / 'receipt.json').read_text())
    assert receipt['complete'] and 'failure' not in receipt
    rows = list(csv.DictReader((folder / 'runs.csv').open()))
    summary = list(csv.DictReader((folder / 'summary.csv').open()))
    assert len(receipt['runs']) == expected_processes
    assert len(rows) == receipt['raw_rows'] == expected_rows
    assert len(summary) == receipt['summary_rows'] == expected_summary
    assert sha(folder / 'runs.csv') == receipt['runs_sha256']
    assert sha(folder / 'summary.csv') == receipt['summary_sha256']
    return receipt, rows, summary, {
        'processes': expected_processes, 'raw_rows': expected_rows, 'summary_rows': expected_summary,
        'receipt_sha256': sha(folder / 'receipt.json'), 'runs_sha256': sha(folder / 'runs.csv'),
        'summary_sha256': sha(folder / 'summary.csv'), 'bindings': bind(root, receipt),
        'binaries': receipt['binaries'], 'source_commit': receipt['source_commit'],
        'source_sha256': receipt['source_sha256'],
        'elapsed_seconds': receipt['elapsed_s'],
    }


def exact_stdout(row, fields, strings, booleans, fixed_float=None):
    parts = []
    for key in fields:
        value = row[key]
        if key in strings:
            encoded = json.dumps(value)
        elif key in booleans:
            encoded = value.lower()
        elif key == fixed_float:
            encoded = format(float(value), '.6f')
        else:
            encoded = value or 'null'
        parts.append(json.dumps(key) + ':' + encoded)
    return '{' + ','.join(parts) + '}\n'


def check_order(receipt, fixed):
    """Check actual recorded positions, without importing the campaign runner."""
    orders = {}
    for record in receipt['runs']:
        key = (record['condition'], record['repeat'])
        if fixed:
            label = record['algorithm']
        else:
            label = (record['build'], record['command'][1])
        orders.setdefault(key, []).append(label)
    size = 3 if fixed else 5
    expected_labels = ({'trace_release', 'edge_release', 'partition_release'} if fixed else
                       {('release', 'cut'), ('edge', 'cut'), ('partition', 'cut'),
                        ('release', 'arc_swap'), ('release', 'rwlock_arc')})
    positions = {}
    for (condition, repeat), labels in orders.items():
        if not fixed:
            assert all(labels[i] == labels[i + 1] for i in range(0, len(labels), 2))
            labels = labels[::2]
        assert len(labels) == size and set(labels) == expected_labels
        for position, label in enumerate(labels):
            positions.setdefault((condition, label), []).append(position)
    assert len(positions) == (12 * 3 if fixed else 6 * 5)
    assert all(len(p) == len(set(p)) == 3 for p in positions.values())
    return {'condition_variant_checks': len(positions), 'distinct_positions_per_variant': 3,
            'available_positions': size,
            'all_positions_covered_per_condition': fixed}


def expected_trace(n, commits, full, root):
    # Pure identities/versions independent of address, Hash order or collector.
    versions, ids, checksum = [0] * n, list(range(n)), 0
    for op in range(commits):
        key, version = op * 104729 % n, op + 1
        if full:
            versions = [version] * n
            ids = [n + op * n + k for k in range(n)]
        else:
            versions[key], ids[key] = version, n + op
        checksum += (version & 255) + version + ids[key]
        checksum += key if root else 0
    checksum += sum((v & 255) + v + i for v, i in zip(versions, ids))
    return checksum % (1 << 64)


def fixed_count(root):
    receipt, rows, summary, out = load_evidence(root, 'partition', 108, 108, 36)
    keys = ['condition', 'algorithm', 'keys', 'payload_bytes', 'commits', 'native_mutations',
            'pattern', 'held', 'hashes', 'collection_batch']
    out['aggregation'] = aggregate_check(rows, summary, keys)
    out['order_checks'] = check_order(receipt, True)
    fields = list(rows[0])[list(rows[0]).index('algorithm'):]
    strings, booleans = {'algorithm', 'pattern', 'held', 'hashes'}, {'pin_ok', 'correct', 'per_identity_drop_check'}
    cross_checksums, grouped = {}, {}
    for row, run in zip(rows, receipt['runs']):
        assert run['status'] == 0 and run['stderr'] == ''
        assert run['algorithm'] == row['algorithm']
        assert run['condition'] == row['condition'] and run['repeat'] == int(row['repeat'])
        assert run['command'][0] == receipt['binaries'][row['algorithm']]['path']
        assert run['command'][1:] == [row[k] for k in ['keys', 'payload_bytes', 'commits', 'pattern', 'held', 'hashes', 'collection_batch']]
        stdout = exact_stdout(row, fields, strings, booleans)
        assert hashlib.sha256(stdout.encode()).hexdigest() == run['stdout_sha256']
        assert all(row[k] == 'True' for k in booleans)
        near(row['process_wall_s'], run['wall_s'])
        near(row['process_cpu_s'], run['cpu_s'])
        n, m, batch = int(row['keys']), int(row['commits']), int(row['collection_batch'])
        full, held_root = row['pattern'] == 'full', row['held'] == 'root'
        partition = row['algorithm'] == 'partition_release'
        mutations = m * n if full else m
        current_births = n if full else 1
        held_old = n if full and held_root else min(n, m) if held_root else 1
        calls = (m + batch - 1) // batch
        assert int(row['native_mutations']) == mutations
        assert int(row['created']) == int(row['dropped']) == n + mutations
        assert int(row['detached_views']) == int(row['reclaimed_views']) == m
        assert int(row['reclaimed_objects']) == mutations
        assert int(row['held_live_objects']) == n + held_old
        assert int(row['held_reclaimed_objects']) == mutations - held_old
        assert int(row['held_retained_views']) == int(held_root)
        assert int(row['held_retained_objects']) == (held_old if partition else n + held_old - current_births)
        assert int(row['final_retained_objects']) == (0 if partition else n - current_births)
        assert int(row['final_retained_deaths']) == 0
        assert int(row['held_collection_calls']) == calls
        assert int(row['collection_calls']) == calls + 1
        assert int(row['scanned_slots']) == 3 * (calls + 1)
        assert int(row['collection_ns']) == int(row['held_collection_ns']) + int(row['final_drain_ns'])
        assert int(row['lifecycle_wall_ns']) == int(row['setup_ns']) + int(row['post_setup_wall_ns'])
        assert int(row['operation_wall_ns']) >= int(row['held_collection_ns'])
        assert int(row['post_setup_wall_ns']) >= int(row['operation_wall_ns']) + int(row['final_drain_ns']) + int(row['domain_drop_ns'])
        assert float(row['process_wall_s']) * 1e9 >= int(row['lifecycle_wall_ns'])
        near(row['operation_commits_per_s'], m * 1e9 / int(row['operation_wall_ns']))
        near(row['post_setup_completed_commits_per_s'], m * 1e9 / int(row['post_setup_wall_ns']))
        near(row['lifecycle_commits_per_s'], m * 1e9 / int(row['lifecycle_wall_ns']))
        near(row['lifecycle_native_mutations_per_s'], mutations * 1e9 / int(row['lifecycle_wall_ns']))
        near(row['process_cpu_ns_per_commit'], run['cpu_s'] * 1e9 / m)
        expect_checksum = expected_trace(n, m, full, held_root)
        assert int(row['checksum']) == expect_checksum
        assert cross_checksums.setdefault(row['condition'], expect_checksum) == expect_checksum
        endpoints = [min((i + 1) * batch, m) for i in range(calls)]
        held_at = [n if full and held_root else min(n, end) if held_root else 1 for end in endpoints]
        before = [0] + held_at[:-1]
        new_mutations = [((end - (endpoints[i - 1] if i else 0)) * (n if full else 1)) for i, end in enumerate(endpoints)]
        assert int(row['max_live_before_collection']) == max(n + old + fresh for old, fresh in zip(before, new_mutations))
        assert int(row['max_retained_views']) == int(held_root)
        assert int(row['max_retained_objects']) == (held_old if partition else n + held_old - current_births)
        if row['algorithm'] in ('edge_release', 'partition_release'):
            held_examined = sum(new_mutations) + sum(before)
            assert int(row['held_examined_deaths']) == held_examined
            assert int(row['examined_deaths']) == held_examined + held_old
            assert int(row['held_historical_queries']) == (held_examined if held_root else 0)
            assert int(row['historical_queries']) == (held_examined if held_root else 0)
            assert int(row['held_retained_deaths']) == int(row['max_retained_deaths']) == held_old
            assert int(row['max_examined_deaths_per_pass']) == max([a + b for a, b in zip(new_mutations, before)] + [held_old])
            assert int(row['marked_objects']) == int(row['held_marked_objects']) == 0
            if partition:
                for field in ['held_indexed_births', 'indexed_births', 'held_indexed_owners',
                              'max_indexed_owners', 'max_indexed_owners_before_deaths']:
                    assert int(row[field]) == 0
            else:
                cumulative_births = [end * (n if full else 1) - current_births + (0 if held_root else n) for end in endpoints]
                cumulative_reclaims = [end * (n if full else 1) - old for end, old in zip(endpoints, held_at)]
                owners_after = [births - dead for births, dead in zip(cumulative_births, cumulative_reclaims)]
                owners_before_deaths = [births - dead for births, dead in zip(cumulative_births, [0] + cumulative_reclaims[:-1])]
                owners_before_deaths.append(n + mutations - current_births - cumulative_reclaims[-1])
                assert int(row['max_indexed_owners']) == max(owners_after + [n - current_births])
                assert int(row['max_indexed_owners_before_deaths']) == max(owners_before_deaths)
                assert int(row['held_indexed_births']) == (mutations - current_births if held_root else n + mutations - current_births)
                assert int(row['indexed_births']) == n + mutations - current_births
                assert int(row['held_indexed_owners']) == (held_old - current_births if held_root else n + held_old - current_births)
        else:
            assert row['algorithm'] == 'trace_release'
            assert int(row['held_marked_objects']) == sum(n + old for old in held_at)
            assert int(row['marked_objects']) == sum(n + old for old in held_at) + n
            for field in ['examined_deaths', 'indexed_births', 'historical_queries', 'held_retained_deaths',
                          'held_indexed_owners', 'max_retained_deaths', 'max_indexed_owners',
                          'max_indexed_owners_before_deaths', 'max_examined_deaths_per_pass']:
                assert int(row[field]) == 0
        grouped.setdefault((row['condition'], row['algorithm']), []).append(row)
    derived = []
    for (condition, algorithm), group in sorted(grouped.items()):
        metrics = {}
        for field in ['setup_ns', 'operation_wall_ns', 'held_collection_ns', 'final_drain_ns',
                      'domain_drop_ns', 'post_setup_wall_ns', 'lifecycle_wall_ns', 'process_wall_s',
                      'process_cpu_s', 'process_cpu_ns_per_commit', 'max_live_before_collection',
                      'held_live_objects', 'created', 'dropped',
                      'operation_commits_per_s', 'post_setup_completed_commits_per_s',
                      'lifecycle_commits_per_s', 'lifecycle_native_mutations_per_s',
                      'held_retained_objects', 'held_retained_deaths', 'held_indexed_owners',
                      'examined_deaths', 'indexed_births', 'historical_queries', 'marked_objects',
                      'max_indexed_owners_before_deaths', 'max_examined_deaths_per_pass']:
            metrics[field] = triple([float(row[field]) for row in group])
        for field in ['operation_wall_ns', 'post_setup_wall_ns', 'lifecycle_wall_ns']:
            metrics[field.replace('_ns', '_ns_per_commit')] = triple([int(row[field]) / int(row['commits']) for row in group])
        metrics['setup_fraction_of_lifecycle'] = triple([int(row['setup_ns']) / int(row['lifecycle_wall_ns']) for row in group])
        derived.append({'condition': condition, 'algorithm': algorithm, 'metrics': metrics})
    out.update(exact_stdout_hashes=108, mathematical_checksum_checks=108,
               exact_native_counter_checks=108, deterministic_metadata_checks=108,
               checksum_by_condition=cross_checksums, derived_results=derived)
    return out


def concurrent(root):
    receipt, rows, summary, out = load_evidence(root, 'partition-concurrent', 180, 540, 180)
    keys = ['condition', 'build', 'backend', 'keys', 'payload_bytes', 'readers', 'writers',
            'query', 'write_pattern', 'mode', 'offered_writes_per_s', 'collector_policy', 'role']
    out['aggregation'] = aggregate_check(rows, summary, keys)
    out['order_checks'] = check_order(receipt, False)
    fields = list(rows[0])[6:]
    strings = {'backend', 'query', 'write_pattern', 'mode', 'role', 'collector_policy'}
    booleans = {'pin_ok', 'correct'}
    candidates = inline = 0
    samples, grouped = {'reader': [], 'writer': []}, {}
    for i, record in enumerate(receipt['runs']):
        r, w, c = rows[3 * i:3 * i + 3]
        assert [row['role'] for row in (r, w, c)] == ['reader', 'writer', 'collector']
        assert record['status'] == 0 and record['stderr'] == ''
        command = record['command']
        expected_backend = {'release': 'cut_release', 'edge': 'cut_edge_release', 'partition': 'cut_partition_release'}[record['build']] if command[1] == 'cut' else command[1]
        assert command[0] == receipt['binaries'][record['build']]['path']
        assert command[8] == '500'
        assert [command[j] for j in (2, 3, 4, 5, 6, 7, 9, 10)] == [r[k] for k in ['keys', 'payload_bytes', 'readers', 'writers', 'query', 'mode', 'offered_writes_per_s', 'collector_policy']]
        stdout = ''.join(exact_stdout(row, fields, strings, booleans, 'ops_per_s') for row in (r, w, c))
        assert hashlib.sha256(stdout.encode()).hexdigest() == record['stdout_sha256']
        for row in (r, w, c):
            assert row['backend'] == expected_backend
            assert row['condition'] == record['condition'] and row['build'] == record['build']
            assert int(row['repeat']) == record['repeat']
            assert row['pin_ok'] == row['correct'] == 'True'
            near(row['process_wall_s'], record['wall_s'])
            near(row['process_cpu_s'], record['cpu_s'])
            near(row['completed_writes_per_lifecycle_s'], int(w['operations']) * 1e9 / int(c['lifecycle_wall_ns']))
            elapsed = int(row['elapsed_ns'])
            near(row['ops_per_s'], int(row['operations']) * 1e9 / elapsed if elapsed else 0, absolute=5.1e-7)
            q = [int(row[k]) for k in ('p50_ns', 'p95_ns', 'p99_ns', 'p999_ns') if row[k]]
            assert q == sorted(q)
            assert bool(q) == (int(row['samples']) > 0)
            if row['role'] in samples and int(row['samples']):
                samples[row['role']].append(int(row['samples']))
        assert int(w['attempts']) == int(w['operations']) + int(w['failed'])
        if int(w['writers']) == 1:
            assert int(w['failed']) == 0
        assert int(r['operations']) % 64 == int(w['operations']) % 16 == 0
        if r['mode'] == 'throughput':
            assert int(r['samples']) == int(w['samples']) == 0
        else:
            assert int(w['samples']) == int(w['operations'])
            assert int(r['samples']) == int(r['operations']) // 64
        assert int(w['offered_writes_per_s']) == int(w['pacing_skipped']) == 0
        assert int(c['phase_wall_ns']) >= max(int(r['elapsed_ns']), int(w['elapsed_ns']))
        assert int(c['lifecycle_wall_ns']) >= int(c['phase_wall_ns']) + int(c['domain_drop_ns'])
        assert record['wall_s'] * 1e9 >= int(c['lifecycle_wall_ns'])
        if expected_backend.startswith('cut'):
            assert int(c['reclaimed_roots']) == int(c['reclaimed_entries']) == int(w['operations'])
            assert int(c['final_pending_roots']) == 0
            assert int(c['final_pending_entries']) == (0 if expected_backend == 'cut_partition_release' else int(c['keys']) - 1)
            candidates += 1
        if r['collector_policy'] == 'inline64':
            assert int(w['writers']) == 1
            assert int(c['collector_passes']) == int(w['operations']) // 64
            inline += 1
        grouped.setdefault((r['condition'], r['backend'], r['mode']), []).append((r, w, c))
    assert candidates == 108 and inline == 36
    derived = []
    for (condition, backend, mode), group in sorted(grouped.items()):
        metrics = {}
        for prefix, index, fields in [('reader', 0, ['ops_per_s', 'samples', 'p50_ns', 'p99_ns', 'p999_ns']),
                                      ('writer', 1, ['ops_per_s', 'samples', 'p50_ns', 'p99_ns', 'p999_ns', 'operations', 'failed']),
                                      ('collector', 2, ['completed_writes_per_lifecycle_s', 'process_cpu_s', 'process_wall_s', 'lifecycle_wall_ns', 'phase_wall_ns', 'domain_drop_ns', 'final_drain_ns', 'collector_ns', 'collector_passes', 'max_pending_roots_observed', 'max_retained_roots_observed', 'max_retained_entries_observed'])]:
            for field in fields:
                values = [float(batch[index][field]) for batch in group if batch[index][field] != '']
                if values:
                    assert len(values) == 3
                    metrics[prefix + '_' + field] = triple(values)
        metrics['failed_per_successful_write'] = triple([int(w['failed']) / int(w['operations']) for r, w, c in group])
        metrics['cpu_ns_per_completed_write'] = triple([float(c['process_cpu_s']) * 1e9 / int(w['operations']) for r, w, c in group])
        metrics['online_collection_ns_per_completed_write'] = triple([int(c['collector_ns']) / int(w['operations']) for r, w, c in group])
        derived.append({'condition': condition, 'backend': backend, 'mode': mode, 'metrics': metrics})
    out.update(exact_stdout_hashes=180, candidate_conservation_runs=candidates,
               inline_batch_checks=inline, minimum_nonempty_latency_sample_counts={k: min(v) for k, v in samples.items()},
               derived_results=derived)
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--root', type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args()
    first, second = fixed_count(args.root), concurrent(args.root)
    assert first['source_sha256'] == second['source_sha256'], 'campaign code snapshots differ'
    out = {'complete': True, 'scope': 'separate mathematical/CSV recomputation; audit author also wrote the measurement harness; independent source review is separate',
           'source_commit': first['source_commit'],
           'source_commits': {'fixed_count': first['source_commit'], 'concurrent': second['source_commit']},
           'source_snapshots_identical': True, 'fixed_count': first, 'concurrent': second,
           'limitations': [
               'The exact metadata formulas concern this fixed sequential no-resurrection trace, not arbitrary concurrent executions.',
               'Zero marked_objects under edge support is not zero collection work: owner-index arrivals, candidate revisits and historical membership are separately charged.',
               'historical_queries omits each collision-fibre pointer comparison and marked_objects omits duplicate insertion attempts; the counters cannot be added as interchangeable cost units.',
               'Only the C3 Edge control has owner-index arrival. Partition counts current support plus one-shot pending deaths without a birth-owner inventory; zero retained_objects means zero pending deaths, not zero live current objects.',
               'Fixed-count native ledger and checks add identical diagnostic work, while concurrent timing uses the separate native benchmark path.',
               'Raw per-operation latency samples are unavailable; this audit validates emitted quantiles/aggregation and does not independently reconstruct their per-run sample selection.',
               'All concurrent workloads are saturated; actual write rates differ, so reader tail ratios are not fixed-load causal effects.',
               'Observed ownership counts are not RSS/PSS or continuous concurrent allocation peaks; CPU is whole-process usage and collection time is wall time.',
           ]}
    path = args.root / 'results/c4-audit.json'
    path.write_text(json.dumps(out, indent=2, sort_keys=True) + '\n')
    print(json.dumps({'complete': True, 'source_commit': out['source_commit'],
                      'fixed_count': {k: first[k] for k in ['processes', 'raw_rows', 'summary_rows', 'aggregation', 'mathematical_checksum_checks']},
                      'concurrent': {k: second[k] for k in ['processes', 'raw_rows', 'summary_rows', 'aggregation', 'candidate_conservation_runs']}}, indent=2))


if __name__ == '__main__':
    main()
