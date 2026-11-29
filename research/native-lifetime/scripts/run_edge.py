#!/usr/bin/env python3
"""Fixed-count native-path discriminators; never import prior timing results."""

import argparse
import hashlib
import json
import math
from pathlib import Path
import random
import resource
import statistics
import subprocess
import time

from run_campaign import REPO, ROOT, capture, hardware, sha, write_csv, write_json


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--trace-binary', type=Path, default=ROOT / 'prototype/target/release/edge-trace-release')
    parser.add_argument('--edge-binary', type=Path, default=ROOT / 'prototype/target/release/edge-support-release')
    parser.add_argument('--partition-binary', type=Path)
    parser.add_argument('--out', type=Path)
    parser.add_argument('--repeats', type=int, default=3)
    parser.add_argument('--budget', type=int, default=120)
    parser.add_argument('--seed', type=int, default=330503)
    parser.add_argument('--smoke', action='store_true')
    args = parser.parse_args()
    family = 'partition' if args.partition_binary else 'edge'
    out = args.out or ROOT / 'results' / (family + '-smoke' if args.smoke else family)
    out.mkdir(parents=True, exist_ok=True)
    receipt_path = out / 'receipt.json'
    if receipt_path.exists():
        raise FileExistsError(f'Preserve prior evidence; choose a fresh output directory: {out}')
    binaries = {'trace_release': args.trace_binary.resolve(), 'edge_release': args.edge_binary.resolve()}
    if args.partition_binary:
        binaries['partition_release'] = args.partition_binary.resolve()
    features = {
        'trace_release': ['release-narrowing'],
        'edge_release': ['release-narrowing', 'edge-support'],
        'partition_release': ['release-narrowing', 'edge-support', 'edge-ownership'],
    }
    paths = [p for parent in (ROOT / 'prototype', ROOT / 'scripts')
             for p in sorted(parent.rglob('*')) if p.is_file()
             and 'target' not in p.parts and '__pycache__' not in p.parts]
    paths += [ROOT / 'EXPERIMENTS.md']
    # A row is (name, keys, bytes, commits, pattern, held rights, hash mode, batch).
    conditions = []
    for keys in (64, 1024, 16384):
        for held in ('root', 'entry'):
            conditions.append((f'sparse_{keys}_{held}', keys, 4096, 2048, 'sparse', held, 'normal', 64))
    for keys in (1024, 16384):
        for held in ('root', 'entry'):
            conditions.append((f'collision_{keys}_{held}', keys, 4096, 2048, 'sparse', held, 'constant', 64))
    for held in ('root', 'entry'):
        conditions.append((f'full_64_{held}', 64, 4096, 64, 'full', held, 'normal', 64))
    if args.smoke:
        conditions = [
            ('smoke_sparse_entry', 8, 4096, 64, 'sparse', 'entry', 'normal', 64),
            ('smoke_sparse_root', 8, 4096, 64, 'sparse', 'root', 'normal', 64),
            ('smoke_constant_root', 8, 4096, 64, 'sparse', 'root', 'constant', 64),
            ('smoke_full_root', 8, 4096, 64, 'full', 'root', 'normal', 64),
        ]
    conditions = random.Random(args.seed).sample(conditions, len(conditions))
    receipt = {
        'scope': 'single-thread fixed-successful-count native paths with held initial permissions; not a concurrency or per-operation tail benchmark',
        'source_commit': capture(['git', 'rev-parse', 'HEAD']),
        'source_status': capture(['git', 'status', '--short']),
        'source_sha256': {str(p.relative_to(REPO)): sha(p) for p in paths},
        'compiler': capture(['/home/agent/.cargo/bin/rustc', '+1.100.0', '-Vv']),
        'binaries': {name: {'path': str(path), 'sha256': sha(path),
                            'features': features[name]}
                     for name, path in binaries.items()},
        'settings': {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()},
        'output_directory': str(out), 'hardware': hardware(),
        'planned_conditions': conditions,
        'timing': 'lifecycle includes native payload/map initialization through held release, final collect, current identity checks, Domain drop and destructor ledger verification; post_setup retains all completion work but subtracts initialization; operation window includes inline collect64, current get and held checks',
        'instrumentation': 'same borrowed atomic construction/drop counters and per-identity drop ledger in both variants; no per-payload Arc; ledger/expected-state allocation precedes lifecycle clock and is included in process CPU/wall',
        'compiler_observation': 'black_box at actual Domain/Participant/Guard/Collector receivers and native byte access is intended to inhibit private-local scalarization; actual optimized acquisition/publication/collection paths require separate disassembly review',
        'initialization': 'Domain::new performs the existing O(N^2) duplicate-key validation; initialization cost is retained separately and included in lifecycle',
        'full_replace': 'each full replacement pays the existing per-change metadata staging and private-birth filtering; no direct directory bypass',
        'sparse_keys': 'key = (operation * 104729) modulo N; N is a power of two, so each N-operation period visits every key once and large collision cases do not restrict queries to a short directory prefix',
        'counters': 'marked_objects is per-pass unique marked support cardinality, not all visits; historical_queries counts root-membership queries, not collision-fibre comparisons; index/death counts are entries, not allocation bytes',
        'index_accounting': 'only edge_release has an owner index: indexed_births minus reclaimed_objects, with maximum before deaths including this pass arrivals; trace and partition index fields are zero because those inventories are absent',
        'retained_objects_contract': 'Trace/Edge retained_objects counts owners outside the current birth vector, including reachable current objects; Partition counts pending death obligations only and excludes all current support. Compare the independent native live/identity ledger for equal physical support, not those differently scoped metadata fields.',
        'retention': 'max_live_before_collection is sampled after each successful commit in this sequential no-private-supersession schedule; retained maxima are after-pass observations, not RSS/PSS',
        'ordering': ('seeded condition order; three-build cyclic rotations give every build every position once per condition across three rounds, not all six permutations' if args.partition_binary else
                     'seeded condition order, variant order alternates by round and condition; aggregate first positions balanced, each condition has a 2:1 order split across three rounds'),
        'runs': [], 'complete': False,
    }
    write_json(receipt_path, receipt)
    rows = []
    checksums = {}
    start = time.monotonic()
    for repeat in range(args.repeats):
        for ci, condition in enumerate(conditions):
            name, keys, payload, commits, pattern, held, hashes, batch = condition
            order = list(binaries)
            if args.partition_binary:
                shift = (repeat + ci) % len(order)
                order = order[shift:] + order[:shift]
                if ci % 2:
                    order.reverse()
            elif (repeat + ci) % 2:
                order.reverse()
            for algorithm in order:
                if time.monotonic() - start >= args.budget:
                    receipt['failure'] = 'total budget exhausted; partial evidence retained'
                    write_json(receipt_path, receipt)
                    raise TimeoutError(receipt['failure'])
                command = [str(binaries[algorithm]), str(keys), str(payload), str(commits),
                           pattern, held, hashes, str(batch)]
                before = resource.getrusage(resource.RUSAGE_CHILDREN)
                wall = time.monotonic()
                try:
                    run = subprocess.run(command, cwd=REPO, text=True, capture_output=True, timeout=30)
                except subprocess.TimeoutExpired:
                    receipt['failure'] = {'kind': 'child timeout', 'command': command,
                                          'repeat': repeat, 'condition': name}
                    write_json(receipt_path, receipt)
                    raise
                after = resource.getrusage(resource.RUSAGE_CHILDREN)
                record = {'repeat': repeat, 'condition': name, 'algorithm': algorithm,
                          'command': command, 'status': run.returncode,
                          'wall_s': time.monotonic() - wall,
                          'cpu_s': after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime,
                          'stdout_sha256': hashlib.sha256(run.stdout.encode()).hexdigest(),
                          'stderr': run.stderr[-4000:]}
                receipt['runs'].append(record)
                write_json(receipt_path, receipt)
                if run.returncode:
                    raise RuntimeError(record)
                decoded = [json.loads(line) for line in run.stdout.splitlines() if line.strip()]
                if len(decoded) != 1:
                    raise RuntimeError('expected exactly one complete native-path result')
                row = decoded[0]
                expected_checksum = checksums.setdefault(name, row['checksum'])
                assert row['checksum'] == expected_checksum, 'same trace must produce the same checksum'
                assert row['algorithm'] == algorithm
                assert row['pin_ok'] and row['correct'] and row['per_identity_drop_check']
                assert (row['keys'], row['payload_bytes'], row['commits'], row['pattern'], row['held'],
                        row['hashes'], row['collection_batch']) == tuple(condition[1:])
                assert row['created'] == row['dropped'] == keys + row['native_mutations']
                assert row['reclaimed_views'] == row['detached_views'] == commits
                assert row['reclaimed_objects'] == row['native_mutations']
                assert row['post_setup_wall_ns'] >= row['operation_wall_ns'] + row['final_drain_ns'] + row['domain_drop_ns']
                assert row['lifecycle_wall_ns'] == row['setup_ns'] + row['post_setup_wall_ns']
                assert record['wall_s'] * 1e9 >= row['lifecycle_wall_ns']
                rows.append(dict(
                    repeat=repeat, condition=name,
                    process_wall_s=record['wall_s'], process_cpu_s=record['cpu_s'],
                    operation_commits_per_s=commits * 1e9 / row['operation_wall_ns'],
                    post_setup_completed_commits_per_s=commits * 1e9 / row['post_setup_wall_ns'],
                    lifecycle_commits_per_s=commits * 1e9 / row['lifecycle_wall_ns'],
                    lifecycle_native_mutations_per_s=row['native_mutations'] * 1e9 / row['lifecycle_wall_ns'],
                    process_cpu_ns_per_commit=record['cpu_s'] * 1e9 / commits,
                    **row))
                write_csv(out / 'runs.csv', rows)
            print(json.dumps({'repeat': repeat, 'condition': name, 'rows': len(rows),
                              'elapsed_s': round(time.monotonic() - start, 3)}), flush=True)

    keys = ['condition', 'algorithm', 'keys', 'payload_bytes', 'commits', 'native_mutations',
            'pattern', 'held', 'hashes', 'collection_batch']
    grouped = {}
    for row in rows:
        grouped.setdefault(tuple(row[k] for k in keys), []).append(row)
    summary = []
    for key, group in sorted(grouped.items()):
        assert len(group) == args.repeats
        row = dict(zip(keys, key), repeats=len(group))
        for metric, value in group[0].items():
            if metric in keys + ['repeat'] or isinstance(value, bool):
                continue
            values = [sample[metric] for sample in group]
            assert all(isinstance(value, (int, float)) and math.isfinite(value) for value in values)
            for suffix, aggregate in [('median', statistics.median), ('min', min), ('max', max)]:
                row[metric + '_' + suffix] = aggregate(values)
        summary.append(row)
    write_csv(out / 'summary.csv', summary)
    changed = [name for name, digest in receipt['source_sha256'].items() if sha(REPO / name) != digest]
    changed += ['binary:' + name for name, path in binaries.items()
                if sha(path) != receipt['binaries'][name]['sha256']]
    receipt.update(complete=not changed, elapsed_s=time.monotonic() - start,
                   raw_rows=len(rows), summary_rows=len(summary),
                   runs_sha256=sha(out / 'runs.csv'), summary_sha256=sha(out / 'summary.csv'))
    if changed:
        receipt['failure'] = {'source_or_binary_changed': changed}
    write_json(receipt_path, receipt)
    if changed:
        raise RuntimeError(receipt['failure'])
    print(json.dumps({'complete': True, 'processes': len(rows), 'seconds': receipt['elapsed_s']}))


if __name__ == '__main__':
    main()
