#!/usr/bin/env python3
"""Tiny correctness admission, not an accepted comparative timing campaign."""
import hashlib
import json
from pathlib import Path
import subprocess

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
BINARY = HERE / 'target/release/bench-coordination'


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def quantile(histogram, count, numerator, denominator):
    rank = (count - 1) * numerator // denominator
    seen = 0
    for value, frequency in histogram:
        seen += frequency
        if seen > rank:
            return value
    raise AssertionError('rank outside histogram')


def check(output):
    row = json.loads(output)
    total = row['threads'] * row['operations_per_thread']
    reads = total // 100 * row['read_percent']
    writes = total - reads
    assert row['correct'] and row['coordinator_pin_ok']
    assert (row['completed_reads'], row['completed_writes']) == (reads, writes)
    assert row['full_lifecycle_ns'] >= row['lifecycle_ns'] >= row['phase_ns'] > 0
    assert row['full_lifecycle_cpu_ns'] >= row['lifecycle_cpu_ns'] >= row['phase_cpu_ns'] > 0
    assert len(row['workers']) == row['threads']
    assert all(w['pin_ok'] and w['operations'] == row['operations_per_thread']
               and 0 <= w['start_lag_ns'] <= w['finish_ns'] <= row['phase_ns']
               for w in row['workers'])
    for role, count in [('read', reads), ('write', writes)]:
        dist = row[f'{role}_latency']
        expected = count if row['pass'] == 'latency' else 0
        hist = dist['histogram']
        assert dist['samples'] == sum(n for _, n in hist) == expected
        assert all(n > 0 for _, n in hist)
        assert all(hist[i][0] < hist[i + 1][0] for i in range(len(hist) - 1))
        for field, numerator, denominator in [('p50_ns', 1, 2), ('p95_ns', 95, 100),
                                             ('p99_ns', 99, 100), ('p999_ns', 999, 1000),
                                             ('max_ns', 1, 1)]:
            assert dist[field] == (quantile(hist, expected, numerator, denominator)
                                   if expected else None)
    for field in ['memory_before', 'memory_ready', 'memory_after_drop']:
        assert row[field]['rss_kib'] >= row[field]['pss_kib'] >= 0
    return {'completed_reads': reads, 'completed_writes': writes,
            'read_samples': row['read_latency']['samples'],
            'write_samples': row['write_latency']['samples'],
            'all_threads_completed': True, 'all_affinity_succeeded': True,
            'exact_histogram_and_quantiles_checked': True,
            'lifecycle_endpoints_ordered': True, 'correct': True}


def main():
    source_files = [HERE / 'src/main.rs', HERE / 'Cargo.toml', HERE / 'Cargo.lock',
                    HERE / 'README.md', Path(__file__).resolve(),
                    REPO / 'Cargo.toml', REPO / 'Cargo.lock']
    source_files += sorted((REPO / 'src').glob('*.rs'))
    source_files += sorted((HERE.parent / 'controls/src').glob('*.rs'))
    source_files += [HERE.parent / 'controls/Cargo.toml', HERE.parent / 'controls/Cargo.lock',
                     REPO / 'research/local-frontier/inline-prototype/src/lib.rs',
                     REPO / 'research/local-frontier/inline-prototype/Cargo.toml']
    hashes = {str(p.relative_to(REPO)): digest(p) for p in source_files}
    results = []
    conditions = [('point', 'uniform', '4', '1000', '90', '64', 'throughput'),
                  ('pair', 'hot', '4', '1000', '50', '64', 'latency'),
                  ('churn', 'uniform', '4', '1000', '50', '4096', 'throughput')]
    for backend in ['baseline', 'stack', 'fair', 'mutex', 'inline', 'parked']:
        for condition in conditions:
            command = [str(BINARY), backend, *condition]
            completed = subprocess.run(command, capture_output=True, text=True, timeout=20)
            assert completed.returncode == 0, completed.stderr
            summary = check(completed.stdout)
            results.append({'arguments': command[1:], 'returncode': completed.returncode,
                            'stdout_sha256': hashlib.sha256(completed.stdout.encode()).hexdigest(),
                            'stderr': completed.stderr, 'summary': summary})
    assert all(digest(REPO / name) == value for name, value in hashes.items())
    receipt = {'purpose': '18-process correctness admission only; no performance ranking',
               'binary_sha256': digest(BINARY), 'source_sha256': hashes,
               'raw_stdout_retained': False,
               'note': 'Only compact noncomparative correctness summaries retained; no timing claim.',
               'processes': results, 'passed': True}
    (HERE / 'ADMISSION.json').write_text(json.dumps(receipt, indent=2, sort_keys=True) + '\n')
    print(json.dumps({'processes': len(results), 'passed': True}))


if __name__ == '__main__':
    main()
