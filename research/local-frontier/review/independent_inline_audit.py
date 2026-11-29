#!/usr/bin/env python3
"""Independent inline-followup arithmetic review; never launches a benchmark.

Derived only from this reviewer's independent R3 audit, preserving that frozen
script unchanged. Neither audit_inline.py nor the original author audit is read,
imported or executed. Per-operation samples are
not retained, so this cannot reconstruct within-process latency quantiles.
"""

import argparse
import csv
from decimal import Decimal
import hashlib
import json
import math
from pathlib import Path
import random
import subprocess


REPO = Path(__file__).resolve().parents[3]
BASELINE = '306d40af3cbf2fa591ddc7735064078ce2000903'
BACKENDS = ('baseline', 'scoped', 'inline')
ROLES = ('reader', 'writer', 'lifecycle')
CONDITIONS = (
    ('read7_hot1024', 1024, 64, 7, 0, 'hot', 'point'),
    ('read1024', 1024, 64, 3, 0, 'disjoint', 'point'),
    ('disjoint4_1024', 1024, 64, 0, 4, 'disjoint', 'point'),
    ('mixed3r4w_disjoint', 1024, 64, 3, 4, 'disjoint', 'point'),
    ('hot4_1024', 1024, 64, 0, 4, 'hot', 'point'),
    ('pair_hot', 1024, 64, 3, 4, 'hot', 'pair'),
)
QUANTILES = ('p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns')
NUMERIC = (
    'keys', 'shards', 'payload_bytes', 'readers', 'writers', 'operations',
    'elapsed_ns', 'ops_per_s', 'checksum', 'samples', *QUANTILES,
    'phase_ns', 'validation_ns', 'drop_ns', 'lifecycle_ns',
    'before_versions', 'after_versions', 'completed_writes',
    'completed_writes_per_lifecycle_s', 'start_lag_ns',
    'process_cpu_s', 'process_wall_s',
)


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def read_json(text):
    def reject(value):
        raise ValueError('nonfinite JSON number: ' + value)
    return json.loads(text, parse_constant=reject)


def git_blob(commit, path):
    return subprocess.check_output(
        ['git', 'show', f'{commit}:{path}'], cwd=REPO,
    )


def rounded_rate(actual, count, nanoseconds, label):
    expected = count * 1e9 / nanoseconds if nanoseconds else 0.0
    require(math.isclose(actual, expected, rel_tol=1e-15, abs_tol=5.1e-7),
            f'{label}: rate {actual} != {expected}')


def triple(values):
    if all(value is None for value in values):
        return {'min': None, 'median': None, 'max': None}
    require(all(value is not None for value in values), 'partial null group')
    ordered = sorted(values)
    require(len(ordered) == 3, 'this review admits three repeats')
    return {'min': ordered[0], 'median': ordered[1], 'max': ordered[2]}


def audit(directory):
    receipt_bytes = (directory / 'receipt.json').read_bytes()
    receipt = read_json(receipt_bytes)
    raw_bytes = (directory / 'raw.jsonl').read_bytes()
    summary_bytes = (directory / 'summary.csv').read_bytes()
    require(receipt['complete'] is True, 'campaign is not complete')
    require('failure' not in receipt, 'receipt records a failure')
    require(sha(raw_bytes) == receipt['raw_sha256'], 'raw hash mismatch')
    require(sha(summary_bytes) == receipt['summary_sha256'], 'summary hash mismatch')
    require(receipt['compiler'].startswith('rustc 1.100.0 '), 'wrong compiler')
    require(receipt['settings']['smoke'] is False, 'development smoke is separate')
    require(receipt['settings']['repeats'] == 3, 'wrong repeat count')
    require(receipt['settings']['milliseconds'] == 400, 'wrong window length')
    require(receipt['hardware']['physical_exclusivity_verified'] is False,
            'unexpected hardware interpretation needs independent review')

    manifest = receipt['source_sha256']
    commit = receipt['source_commit']
    for path, expected_hash in manifest.items():
        require(not Path(path).is_absolute() and '..' not in Path(path).parts,
                f'nonrelative manifest path: {path}')
        require(sha(git_blob(commit, path)) == expected_hash,
                f'source commit mismatch: {path}')
        require(sha((REPO / path).read_bytes()) == expected_hash,
                f'current measured source changed: {path}')
        if path.startswith('src/') or path in ('Cargo.toml', 'Cargo.lock'):
            require(git_blob(commit, path) == git_blob(BASELINE, path),
                    f'production Baseline changed: {path}')
    for crate in ('prototype', 'inline-prototype', 'inline-harness'):
        package = git_blob(commit, f'research/local-frontier/{crate}/Cargo.toml')
        require(b'edition = "2024"' in package, 'wrong edition: ' + crate)
        require(b'rust-version = "1.100.0"' in package, 'wrong rust-version: ' + crate)
    reviewed = {
        'research/local-frontier/inline-prototype/src/lib.rs':
            '7f7eaddd1c91aacff4751f0ae60166d63df5efa18f43a63096182404d01d7fbd',
        'research/local-frontier/inline-harness/src/main.rs':
            '7bb02af4fda8035eb7044995a91f3355fe3c9bb5635cae6f12eaf9877eff050e',
    }
    require(all(manifest.get(path) == digest for path, digest in reviewed.items()),
            'measured source differs from independently reviewed inline source')
    require(receipt['backends'] == list(BACKENDS), 'backend matrix mismatch')
    require(receipt['binary_sha256'] ==
            'd9fdc5d7e46efe30789135849bfeac8056955e60f23af876bda839bcd990dd71',
            'binary differs from inline native-work inspection')
    require(sha(Path(receipt['binary']).read_bytes()) == receipt['binary_sha256'],
            'binary differs from receipt')

    conditions = random.Random(receipt['settings']['seed']).sample(
        list(CONDITIONS), len(CONDITIONS),
    )
    require(receipt['conditions'] == [list(value) for value in conditions],
            'condition matrix or seeded order mismatch')
    expected_order = []
    for repeat in range(3):
        for position, condition in enumerate(conditions):
            offset = (repeat + position) % len(BACKENDS)
            variants = list(BACKENDS[offset:] + BACKENDS[:offset])
            if position % 2:
                variants.reverse()
            modes = ('latency', 'throughput') if (position + repeat) % 2 else (
                'throughput', 'latency')
            for variant in variants:
                for mode in modes:
                    expected_order.append((repeat, condition, variant, mode))

    records = [read_json(line) for line in raw_bytes.splitlines() if line.strip()]
    require(len(records) == len(expected_order) == 108, 'process count mismatch')
    require(receipt['completed_processes'] == len(records), 'receipt count mismatch')
    grouped = {}
    all_rows = []
    raw_rates_checked = 0
    sample_totals = {'reader': 0, 'writer': 0}
    max_start_lag = {'reader': 0, 'writer': 0}
    max_overrun = {'reader': 0, 'writer': 0}
    low_reader_samples = []
    maximum_service = {}
    lifecycle_gaps = []
    for index, (record, expected) in enumerate(zip(records, expected_order)):
        repeat, condition, backend, mode = expected
        name, n, size, readers, writers, pattern, operation = condition
        label = f'process {index} ({name}/{backend}/{mode})'
        require(record['index'] == index and record['repeat'] == repeat
                and record['condition'] == name, label + ': order mismatch')
        expected_command = [receipt['binary'], backend, str(n), str(size),
                            str(readers), str(writers), pattern, operation,
                            mode, '400']
        require(record['command'] == expected_command, label + ': command mismatch')
        require(record['status'] == 0 and record['stderr'] == '',
                label + ': child failure or unexpected stderr')
        require(record['wall_s'] > 0 and record['cpu_s'] >= 0,
                label + ': invalid process time')
        require(sha(record['stdout'].encode()) == record['stdout_sha256'],
                label + ': stdout hash mismatch')
        rows = [read_json(line) for line in record['stdout'].splitlines() if line.strip()]
        require(len(rows) == 3 and [row['role'] for row in rows] == list(ROLES),
                label + ': required role output missing/duplicated/reordered')
        by_role = {row['role']: row for row in rows}
        for row in rows:
            role = row['role']
            row_label = label + '/' + role
            fixed = dict(backend=backend, mode=mode, keys=n, shards=16,
                         payload_bytes=size, readers=readers, writers=writers,
                         pattern=pattern, operation=operation, pin_ok=True, correct=True)
            require(all(row[key] == value for key, value in fixed.items()),
                    row_label + ': semantic/affinity/parameter admission mismatch')
            for field in NUMERIC[:-2]:
                value = row[field]
                require(value is None and field in QUANTILES or
                        isinstance(value, (int, float)) and not isinstance(value, bool)
                        and math.isfinite(value) and value >= 0,
                        row_label + ': invalid numeric field ' + field)
            rounded_rate(row['ops_per_s'], row['operations'], row['elapsed_ns'], row_label)
            rounded_rate(row['completed_writes_per_lifecycle_s'],
                         row['completed_writes'], row['lifecycle_ns'], row_label)
            raw_rates_checked += 2
            require(row['checksum'] < 2 ** 64, row_label + ': checksum outside u64')
            if role != 'lifecycle':
                worker_count = readers if role == 'reader' else writers
                block = 64 if role == 'reader' else 16
                require(row['operations'] % block == 0, row_label + ': partial operation block')
                require(0 <= row['start_lag_ns'] <= row['elapsed_ns'],
                        row_label + ': invalid common-epoch interval')
                if worker_count:
                    require(row['elapsed_ns'] >= 400_000_000,
                            row_label + ': interval ended before deadline')
                    max_overrun[role] = max(max_overrun[role], row['elapsed_ns'] - 400_000_000)
                else:
                    require(row['operations'] == row['elapsed_ns'] == row['samples'] == 0,
                            row_label + ': nonempty absent role')
                max_start_lag[role] = max(max_start_lag[role], row['start_lag_ns'])
                if mode == 'throughput':
                    require(row['samples'] == 0, row_label + ': throughput was sampled')
                elif role == 'writer':
                    require(row['samples'] == row['operations'],
                            row_label + ': writer operation omitted from sampling')
                else:
                    require(row['samples'] <= row['operations'],
                            row_label + ': too many reader samples')
                sample_totals[role] += row['samples']
            if row['samples']:
                observed_quantiles = [row[field] for field in QUANTILES]
                require(all(value is not None for value in observed_quantiles),
                        row_label + ': missing nonempty quantile')
                require(observed_quantiles == sorted(observed_quantiles)
                        and observed_quantiles[-1] <= row['elapsed_ns'],
                        row_label + ': invalid quantile order or endpoint')
                observation = dict(index=index, repeat=repeat, condition=name,
                                   backend=backend, role=role, samples=row['samples'],
                                   max_ns=row['max_ns'])
                if role == 'reader' and row['samples'] < 1000:
                    low_reader_samples.append(observation)
                if role not in maximum_service or row['max_ns'] > maximum_service[role]['max_ns']:
                    maximum_service[role] = observation
            else:
                require(all(row[field] is None for field in QUANTILES),
                        row_label + ': zero-sample quantiles should be null')
            augmented = dict(row, process_cpu_s=record['cpu_s'],
                             process_wall_s=record['wall_s'])
            grouped.setdefault((name, backend, mode, role), []).append(augmented)
            all_rows.append(augmented)
        life = by_role['lifecycle']
        factor = 2 if operation == 'pair' else 1
        require(life['before_versions'] == 32 * writers * factor,
                label + ': warmup version sum mismatch')
        require(life['completed_writes'] == by_role['writer']['operations'],
                label + ': completed write count mismatch')
        require(life['after_versions'] == life['before_versions'] + factor * life['completed_writes'],
                label + ': final version equation failed')
        require(life['operations'] == life['elapsed_ns'] == life['samples'] == 0,
                label + ': lifecycle is not an ordinary operation role')
        require(life['phase_ns'] >= max(by_role['reader']['elapsed_ns'], by_role['writer']['elapsed_ns']),
                label + ': join phase ends before worker interval')
        gap = life['lifecycle_ns'] - life['phase_ns'] - life['validation_ns'] - life['drop_ns']
        require(gap >= 0 and life['lifecycle_ns'] <= record['wall_s'] * 1e9,
                label + ': lifecycle decomposition or process endpoint mismatch')
        lifecycle_gaps.append(gap)

    independently_computed = {}
    for key, rows in grouped.items():
        require(len(rows) == 3, 'missing or duplicate repetition: ' + str(key))
        result = {'repeats': 3}
        for field in NUMERIC:
            for suffix, value in triple([row[field] for row in rows]).items():
                result[field + '_' + suffix] = value
        independently_computed[key] = result
    csv_rows = list(csv.DictReader(summary_bytes.decode().splitlines()))
    require(len(csv_rows) == len(grouped) == receipt['summary_rows'] == 108,
            'summary group count mismatch')
    seen = set()
    summary_cells_checked = 0
    for row in csv_rows:
        key = tuple(row[field] for field in ('condition', 'backend', 'mode', 'role'))
        require(key in independently_computed and key not in seen, 'duplicate/unknown summary key')
        seen.add(key)
        expected = independently_computed[key]
        require(set(row) == set(expected) | {'condition', 'backend', 'mode', 'role'},
                'unexpected summary columns')
        for field, value in expected.items():
            require(row[field] == '' if value is None else
                    Decimal(row[field]) == Decimal(str(value)),
                    f'summary arithmetic mismatch: {key}/{field}')
            summary_cells_checked += 1
    require(seen == set(independently_computed), 'summary omitted a group')

    compact = []
    for condition in CONDITIONS:
        name = condition[0]
        for backend in BACKENDS:
            item = {'condition': name, 'backend': backend}
            for role in ('reader', 'writer'):
                raw_group = grouped[name, backend, 'throughput', role]
                item[role + '_ops_per_s'] = triple([row['ops_per_s'] for row in raw_group])
                raw_group = grouped[name, backend, 'latency', role]
                for field in ('samples', 'p99_ns', 'p999_ns', 'max_ns'):
                    item[role + '_' + field] = triple([row[field] for row in raw_group])
            raw_group = grouped[name, backend, 'throughput', 'lifecycle']
            item['completed_writes_per_lifecycle_s'] = triple([
                row['completed_writes_per_lifecycle_s'] for row in raw_group])
            compact.append(item)
    canonical = [{'key': list(key), 'values': independently_computed[key]}
                 for key in sorted(independently_computed)]
    return {
        'status': 'pass',
        'scope': 'independent inline source/endpoint/retained-aggregate arithmetic audit; not a performance rerun',
        'audit_source_sha256': sha(Path(__file__).read_bytes()),
        'receipt_sha256': sha(receipt_bytes), 'raw_sha256': sha(raw_bytes),
        'summary_sha256': sha(summary_bytes), 'source_commit': commit,
        'manifest_files_verified_against_git_and_current_tree': len(manifest),
        'production_baseline_commit': BASELINE,
        'binary_sha256_verified': receipt['binary_sha256'],
        'processes': len(records), 'role_rows': len(all_rows),
        'summary_groups': len(grouped), 'summary_numeric_cells_checked': summary_cells_checked,
        'raw_rate_equations_checked': raw_rates_checked,
        'version_equations_checked': len(records),
        'samples_total': sample_totals, 'maximum_role_start_lag_ns': max_start_lag,
        'sample_count_bounds': {role: {
            'min': min(row['samples'] for row in all_rows if row['role'] == role and row['samples']),
            'max': max(row['samples'] for row in all_rows if row['role'] == role and row['samples']),
        } for role in ('reader', 'writer')},
        'reader_runs_below_1000_samples': low_reader_samples,
        'maximum_observed_service': maximum_service,
        'maximum_role_deadline_overrun_ns': max_overrun,
        'lifecycle_timestamp_gap_ns': {'min': min(lifecycle_gaps), 'max': max(lifecycle_gaps)},
        'within_process_quantiles_recomputed': False,
        'within_process_quantiles_limit': 'No individual samples in compact raw stdout; only ordering/count/endpoint checks are possible.',
        'reader_sample_count_limit': 'No per-worker operation counts retained; the exact xorshift acceptance stream cannot be regenerated from the pooled count.',
        'aggregate_values_sha256': sha(json.dumps(canonical, sort_keys=True, separators=(',', ':')).encode()),
        'comparisons_from_raw_stdout': compact,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('campaign', type=Path)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    result = audit(args.campaign.resolve())
    args.out.write_text(json.dumps(result, sort_keys=True, indent=2) + '\n')
    print(json.dumps({key: result[key] for key in (
        'status', 'processes', 'role_rows', 'summary_groups',
        'summary_numeric_cells_checked', 'raw_rate_equations_checked',
        'version_equations_checked', 'aggregate_values_sha256',
    )}, sort_keys=True))


if __name__ == '__main__':
    main()
