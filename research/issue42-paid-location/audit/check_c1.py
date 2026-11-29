#!/usr/bin/env python3
"""Non-operator C1 audit: replay integer traces and verify compact run receipts.

This script does not time a store, rerun a benchmark, or reconstruct unarchived
individual latency observations. It independently recomputes read-only answers.
"""
import argparse
from collections import defaultdict
import csv
from functools import lru_cache
import hashlib
import json
import math
from pathlib import Path
import re
import statistics
import subprocess

MASK = (1 << 64) - 1


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


@lru_cache(maxsize=None)
def trace(n, count, warmup):
    state = 0x4D595DF4D0F33173
    seen = set()
    total = 0
    for step in range(warmup + count):
        state ^= (state << 13) & MASK
        state ^= state >> 7
        state ^= (state << 17) & MASK
        key = state % n
        if step < warmup:
            seen.add(key)
        else:
            total = (total + key + 1) & MASK
    return total, len(seen)


def close(got, expected):
    assert math.isclose(got, expected, rel_tol=1e-12, abs_tol=1e-9), (got, expected)


def summarize(rows, latency):
    groups = defaultdict(list)
    for row in rows:
        groups[(row['kind'], row['workload'], row['keys'])].append(row)
    summary = []
    for (kind, work, n), group in sorted(groups.items()):
        assert sorted(row['rep'] for row in group) == [0, 1, 2]
        observations = defaultdict(list)
        for row in group:
            result = row['observation']['data']['result']
            for field in ['ns_per_operation', 'operations_per_second', 'cpu_ns_per_operation']:
                if result[field] is not None:
                    observations[field].append(result[field])
            if result['process_cpu_ns'] is not None:
                observations['mean_process_cpu_cores'].append(result['process_cpu_ns'] / result['elapsed_ns'])
            for endpoint in ['before', 'after']:
                for field in ['rss_kib', 'pss_kib', 'lifetime_rss_peak_kib']:
                    value = result[endpoint][field]
                    if value is not None:
                        observations[endpoint + '_' + field].append(value)
            if result['latency']:
                for field in ['p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns']:
                    value = result['latency'][field]
                    if value is not None:
                        observations[field].append(value)
        metrics = {field: {'min': min(values), 'median': statistics.median(values), 'max': max(values)}
                   for field, values in observations.items()}
        summary.append({'phase': 'latency' if latency else 'throughput', 'kind': kind,
                        'workload': work, 'keys': n, 'repetitions': len(group), 'metrics': metrics})
    return summary


def verify_codegen(repo, binary):
    path = repo / 'research/issue42-paid-location/hardware/codegen-c1.json'
    code = json.loads(path.read_text())
    assert digest(binary) == code['binary_sha256']
    assembly = subprocess.check_output(['objdump', '-d', '-C', str(binary)], text=True)
    findings = []
    for item in code['ordinary_wrappers']:
        start = assembly.index(item['header'])
        end = assembly.find('\n\n', start)
        actual = assembly[start:end].strip()
        assert actual == item['complete_disassembly'].strip(), item['symbol']
        assert 'lock cmpxchg' in actual and 'lock xadd' in actual
        calls = [line.strip() for line in actual.splitlines() if re.search(r'\bcall\b', line)]
        prepare_calls = [line for line in calls if 'prepare_read' in line]
        assert bool(prepare_calls) == item['mentions_prepare_read']
        assert bool(prepare_calls) == (item['symbol'] in {'boxed_old', 'arena_old', 'baseline_read'})
        findings.append({'symbol': item['symbol'], 'prepare_builder_calls': len(prepare_calls),
                         'linked_disassembly_matches': True, 'shared_guard_atomics_present': True})
    return {'binary_sha256': code['binary_sha256'], 'codegen_receipt_sha256': digest(path),
            'ordinary_wrappers': findings,
            'scope': 'Freshly disassembled linked ELF; static instructions, not PMU counts.'}


def verify(repo, directory):
    manifest = json.loads((directory / 'manifest.json').read_text())
    completion = json.loads((directory / 'verification.json').read_text())
    rows = [json.loads(line) for line in (directory / 'runs.jsonl').read_text().splitlines()]
    assert completion['sources_unchanged'] and completion['binary_unchanged']
    assert completion['run_sha256'] == digest(directory / 'runs.jsonl')
    assert len(rows) == completion['rows'] == len(manifest['order'])
    assert len(rows) == (75 if manifest['latency_pass'] else 210)
    bindings = 0
    for relative, expected in manifest['sources'].items():
        content = subprocess.check_output(['git', 'show', f"{manifest['head']}:{relative}"], cwd=repo)
        assert hashlib.sha256(content).hexdigest() == expected, relative
        bindings += 1
    binary = repo / 'research/issue42-paid-location/hardware/controls/target/release/paid-location-controls'
    if binary.exists():
        assert digest(binary) == manifest['binary_sha256']
    counts = {'rows': len(rows), 'git_source_bindings': bindings, 'checksum_checks': 0,
              'warmup_trace_checks': 0, 'metric_checks': 0, 'quantile_order_checks': 0}
    for index, (row, case) in enumerate(zip(rows, manifest['order'])):
        assert row['order'] == index
        assert all(row[key] == value for key, value in case.items())
        assert row['exit_code'] == 0 and not row['timed_out']
        assert row['binary_sha256_before'] == row['binary_sha256_after'] == manifest['binary_sha256']
        observation = row['observation']
        assert observation['kind'] == case['kind']
        assert observation['workload'] == case['workload']
        assert observation['keys'] == case['keys']
        assert observation['latency_pass'] == manifest['latency_pass']
        assert observation['requested_operations'] == manifest['measurement_operations']
        assert observation['shards'] == 16
        n = case['keys']
        work = case['workload']
        state = observation['data']
        result = state['result']
        expected_sum = n * (n + 1) // 2
        assert state['final_resident'] == n and state['final_sum'] == expected_sum
        expected_ops = n if work in {'build', 'resolve'} else manifest['measurement_operations']
        assert result['operations'] == expected_ops
        if work in {'build', 'resolve'}:
            expected_checksum = expected_sum
        else:
            expected_checksum, distinct = trace(n, expected_ops, 10000)
            if work == 'miss':
                expected_checksum = 0
        assert result['checksum'] == expected_checksum
        counts['checksum_checks'] += 1
        if work != 'build':
            warmup = 0 if work == 'resolve' else 10000
            assert result['warmup_operations'] == warmup
            distinct = 0 if warmup == 0 else trace(n, expected_ops, warmup)[1]
            assert result['random_warmup_distinct_keys'] == distinct
            assert result['sequential_measured_trace'] == (work == 'resolve')
            counts['warmup_trace_checks'] += 1
        hint = state['hint']
        if work in {'build', 'resolve', 'hot', 'partial'}:
            width = {'baseline': 24, 'box-old': 48, 'box-narrow': 32,
                     'arena-old': 40, 'arena-narrow': 32}[case['kind']]
            assert hint['hint_width_bytes'] == width
            assert hint['hint_count'] == n and hint['hint_vector_capacity'] >= n
            assert hint['hint_vector_requested_bytes'] == hint['hint_vector_capacity'] * width
            assert hint['all_keys_preresolved'] == (work == 'hot')
        else:
            assert hint == {}
        elapsed = result['elapsed_ns']
        assert elapsed > 0
        close(result['ns_per_operation'], elapsed / expected_ops)
        close(result['operations_per_second'], expected_ops * 1e9 / elapsed)
        counts['metric_checks'] += 2
        if result['process_cpu_ns'] is not None:
            assert result['process_cpu_ns'] >= 0
            close(result['cpu_ns_per_operation'], result['process_cpu_ns'] / expected_ops)
            counts['metric_checks'] += 1
        q = result['latency']
        if manifest['latency_pass']:
            assert q['samples'] == expected_ops
            assert 0 <= q['p50_ns'] <= q['p95_ns'] <= q['p99_ns'] <= q['max_ns']
            if expected_ops >= 100000:
                assert q['p99_ns'] <= q['p999_ns'] <= q['max_ns']
            else:
                assert q['p999_ns'] is None
            counts['quantile_order_checks'] += 1
        else:
            assert q is None
    return {'directory': str(directory), 'head': manifest['head'], 'counts': counts,
            'summary': summarize(rows, manifest['latency_pass']),
            'all_checks_passed': True, 'individual_latency_quantiles_reconstructed': False,
            'note': 'Widths checked for the declared 64-bit target; checksum is an exact read-only trace check.'}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', nargs='+', type=Path)
    parser.add_argument('--repo', type=Path, default=Path(__file__).resolve().parents[3])
    parser.add_argument('--output', type=Path)
    args = parser.parse_args()
    result = {'reviewer': 'lookup_controls; non-author/non-operator of C1 harness',
              'scope': 'Independent integer trace, Git source, ELF and aggregate arithmetic validation',
              'runs': [verify(args.repo, p) for p in args.directory],
              'script_sha256': digest(Path(__file__))}
    binary = args.repo / 'research/issue42-paid-location/hardware/controls/target/release/paid-location-controls'
    result['codegen'] = verify_codegen(args.repo, binary)
    summaries = [row for run in result['runs'] for row in run['summary']]
    for run in result['runs']:
        del run['summary']
    summary_json = Path(__file__).with_name('c1-independent-summary.json')
    summary_json.write_text(json.dumps({'groups': summaries,
        'scope': 'Per-configuration medians and complete min/max across retained runs; no pooled percentile distribution.'}, indent=2) + '\n')
    fields = sorted({field for row in summaries for field in row['metrics']})
    summary_csv = Path(__file__).with_name('c1-independent-summary.csv')
    header = ['phase', 'kind', 'workload', 'keys', 'repetitions'] + [field + '_' + stat for field in fields for stat in ['min', 'median', 'max']]
    with summary_csv.open('w', newline='') as out:
        writer = csv.DictWriter(out, fieldnames=header)
        writer.writeheader()
        for row in summaries:
            flat = {key: row[key] for key in header[:5]}
            for field, values in row['metrics'].items():
                for stat, value in values.items():
                    flat[field + '_' + stat] = value
            writer.writerow(flat)
    result['summary'] = {'groups': len(summaries),
                         'metric_triplets': sum(len(row['metrics']) for row in summaries),
                         'json_sha256': digest(summary_json), 'csv_sha256': digest(summary_csv)}
    rendered = json.dumps(result, indent=2) + '\n'
    if args.output:
        args.output.write_text(rendered)
    print(rendered)


if __name__ == '__main__':
    main()
