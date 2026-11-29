#!/usr/bin/env python3
"""Independent reconstruction of campaign integrity, equations and summaries."""

import argparse
import csv
import hashlib
import json
import math
from pathlib import Path
import subprocess

REPO = Path(__file__).resolve().parents[3]


def sha(data):
    return hashlib.sha256(data).hexdigest()


def median(values):
    ordered = sorted(values)
    middle = len(ordered) // 2
    return ordered[middle] if len(ordered) % 2 else (ordered[middle - 1] + ordered[middle]) / 2


def close(actual, expected):
    return math.isclose(actual, expected, rel_tol=1e-12, abs_tol=1e-5)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('directory', type=Path)
    parser.add_argument('--source-ref', help='exact source-preserving checkpoint for a dirty development smoke')
    args = parser.parse_args()
    receipt = json.loads((args.directory / 'receipt.json').read_text())
    assert receipt['complete'], 'partial campaign is evidence, not an accepted complete matrix'
    raw_bytes = (args.directory / 'raw.jsonl').read_bytes()
    summary_bytes = (args.directory / 'summary.csv').read_bytes()
    assert sha(raw_bytes) == receipt['raw_sha256']
    assert sha(summary_bytes) == receipt['summary_sha256']
    binary = Path(receipt['binary'])
    binary_present = binary.exists()
    if binary_present:
        assert sha(binary.read_bytes()) == receipt['binary_sha256']
    source_checks = 0
    for relative, expected in receipt['source_sha256'].items():
        if receipt['settings']['smoke'] and not args.source_ref:
            data = (REPO / relative).read_bytes()
        else:
            source_ref = args.source_ref or receipt['source_commit']
            data = subprocess.check_output(['git', 'show', f'{source_ref}:{relative}'], cwd=REPO)
        assert sha(data) == expected, relative
        source_checks += 1
    records = [json.loads(line) for line in raw_bytes.splitlines()]
    assert len(records) == receipt['completed_processes']
    expected_runs = {(condition[0], backend, mode, repeat)
                     for condition in receipt['conditions']
                     for backend in ('candidate', 'scoped', 'same_layout_lock', 'baseline')
                     for mode in ('throughput', 'latency')
                     for repeat in range(receipt['settings']['repeats'])}
    assert len(records) == len(expected_runs)
    groups = {}
    semantic_rows = 0
    for index, record in enumerate(records):
        assert record['index'] == index and record['status'] == 0
        assert sha(record['stdout'].encode()) == record['stdout_sha256']
        rows = [json.loads(line) for line in record['stdout'].splitlines()]
        if 'rows' in record:  # Historical development smoke stored both forms.
            assert rows == record['rows']
        by_role = {row['role']: row for row in rows}
        assert set(by_role) == {'reader', 'writer', 'lifecycle'}
        writer = by_role['writer']
        reader = by_role['reader']
        final = by_role['lifecycle']
        expected_runs.remove((record['condition'], writer['backend'], writer['mode'], record['repeat']))
        command = record['command']
        assert len(command) == 10
        assert writer['backend'] == command[1]
        for field, value in zip(('keys', 'payload_bytes', 'readers', 'writers'), command[2:6]):
            assert writer[field] == int(value)
        assert writer['pattern'] == command[6] and writer['operation'] == command[7]
        assert writer['mode'] == command[8]
        factor = 2 if writer['operation'] == 'pair' else 1
        assert final['before_versions'] == 32 * writer['writers'] * factor
        assert final['after_versions'] == final['before_versions'] + writer['operations'] * factor
        assert final['completed_writes'] == writer['operations']
        assert final['lifecycle_ns'] >= final['phase_ns'] + final['validation_ns'] + final['drop_ns']
        assert close(final['completed_writes_per_lifecycle_s'], writer['operations'] * 1e9 / final['lifecycle_ns'])
        assert writer['operations'] % 16 == 0
        assert reader['operations'] % 64 == 0
        for row in rows:
            assert row['pin_ok'] and row['correct']
            if row['elapsed_ns']:
                assert close(row['ops_per_s'], row['operations'] * 1e9 / row['elapsed_ns'])
            else:
                assert row['operations'] == 0 and row['ops_per_s'] == 0
            quantiles = [row[name] for name in ('p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns')]
            if row['samples']:
                assert row['mode'] == 'latency' and all(v is not None and v >= 0 for v in quantiles)
                assert quantiles == sorted(quantiles)
            else:
                assert all(v is None for v in quantiles)
            if row['mode'] == 'throughput':
                assert row['samples'] == 0
            elif row['role'] == 'writer':
                assert row['samples'] == row['operations']
            key = (record['condition'], row['backend'], row['mode'], row['role'])
            groups.setdefault(key, []).append(dict(row, process_cpu_s=record['cpu_s'], process_wall_s=record['wall_s']))
            semantic_rows += 1
    assert not expected_runs
    cells = empty = 0
    with (args.directory / 'summary.csv').open(newline='') as source:
        summaries = list(csv.DictReader(source))
    assert len(summaries) == len(groups) == receipt['summary_rows']
    for summary in summaries:
        key = tuple(summary[field] for field in ('condition', 'backend', 'mode', 'role'))
        rows = groups.pop(key)
        assert len(rows) == int(summary['repeats']) == receipt['settings']['repeats']
        for field, printed in summary.items():
            if field in {'condition', 'backend', 'mode', 'role', 'repeats'}:
                continue
            metric, operation = field.rsplit('_', 1)
            values = [r[metric] for r in rows]
            if all(v is None for v in values):
                assert printed == ''
                empty += 1
                continue
            assert all(v is not None and math.isfinite(v) for v in values)
            expected = {'median': median, 'min': min, 'max': max}[operation](values)
            assert close(float(printed), expected), (key, field, printed, expected)
            cells += 1
    assert not groups
    result = {'accepted': True, 'source_commit': receipt['source_commit'],
              'verified_source_ref': args.source_ref or receipt['source_commit'],
              'processes': len(records), 'stdout_hashes': len(records),
              'semantic_rows': semantic_rows, 'source_hashes': source_checks,
              'numeric_summary_cells': cells, 'empty_summary_cells': empty,
              'local_binary_hash_checked': binary_present,
              'raw_sha256': receipt['raw_sha256'], 'summary_sha256': receipt['summary_sha256'],
              'scope': 'artifact/equation/arithmetic audit; not a memory-safety or machine-code proof'}
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
