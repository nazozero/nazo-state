#!/usr/bin/env python3
"""Bounded C2 discriminators: certificate order and collection placement."""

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
    parser.add_argument('--sc-binary', type=Path, default=ROOT / 'prototype/target/release/bench-sc')
    parser.add_argument('--release-binary', type=Path, default=ROOT / 'prototype/target/release/bench-release')
    parser.add_argument('--edge-binary', type=Path)
    parser.add_argument('--partition-binary', type=Path)
    parser.add_argument('--edge-matrix', action='store_true')
    parser.add_argument('--out', type=Path, default=ROOT / 'results/followup')
    parser.add_argument('--milliseconds', type=int, default=1000)
    parser.add_argument('--repeats', type=int, default=3)
    parser.add_argument('--budget', type=int, default=300)
    parser.add_argument('--seed', type=int, default=330502)
    parser.add_argument('--smoke', action='store_true')
    args = parser.parse_args()
    if (args.out / 'receipt.json').exists():
        parser.error('output already has a receipt; choose a new directory to preserve evidence')
    args.out.mkdir(parents=True, exist_ok=True)
    binaries = {'sc': args.sc_binary.resolve(), 'release': args.release_binary.resolve()}
    if args.edge_matrix:
        if args.edge_binary is None:
            parser.error('--edge-matrix requires --edge-binary')
        binaries = {'release': args.release_binary.resolve(), 'edge': args.edge_binary.resolve()}
        if args.partition_binary:
            binaries['partition'] = args.partition_binary.resolve()
    elif args.partition_binary:
        parser.error('--partition-binary requires --edge-matrix')
    paths = [p for parent in (ROOT / 'prototype', ROOT / 'scripts')
             for p in sorted(parent.rglob('*')) if p.is_file()
             and 'target' not in p.parts and '__pycache__' not in p.parts]
    paths += [ROOT / 'EXPERIMENTS.md']
    receipt = {
        'scope': ('C4 direct ownership-partition concurrent path; three Release builds and matched Arc controls'
                  if args.partition_binary else
                  'C3 edge-support complete concurrent path; two Release builds and matched Arc controls'
                  if args.edge_matrix else
                  'exploratory follow-up; certificate ordering and collection placement are separate hypotheses'),
        'source_commit': capture(['git', 'rev-parse', 'HEAD']),
        'source_status': capture(['git', 'status', '--short']),
        'source_sha256': {str(p.relative_to(REPO)): sha(p) for p in paths},
        'compiler': capture(['/home/agent/.cargo/bin/rustc', '+1.100.0', '-Vv']),
        'binaries': {key: {'path': str(path), 'sha256': sha(path),
                          'feature': {'release': 'release-narrowing',
                                      'edge': 'release-narrowing,edge-support',
                                      'partition': 'release-narrowing,edge-ownership', 'sc': 'default'}[key]}
                     for key, path in binaries.items()},
        'settings': {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()},
        'hardware': hardware(),
        'timing': 'independent throughput/latency processes; all latency-pass writes sampled including inline collect; point reader 1/64 and snapshot reader 1/1',
        'pacing': 'next target is actual start plus period; no catch-up; skipped whole periods counted, actual achieved write rate retained',
        'retention': 'max_*_observed fields are collection-observation maxima, not continuous global allocation or uncut-chain peaks',
        'completion': 'lifecycle_wall_ns starts immediately before the coordinator waits at the start barrier and ends after final validation and Domain drop; includes any remaining barrier/setup wait conservatively; process CPU/wall also includes initialization',
        'runs': [], 'complete': False,
    }
    # Conditions have (name, keys, payload, readers, writers, query, rate, variants).
    # A variant is (binary build, backend selector, collector placement).
    order_variants = [('sc', 'cut', 'background'), ('release', 'cut', 'background')]
    control_variants = [('sc', 'arc_swap', 'background'), ('sc', 'rwlock_arc', 'background')]
    conditions = [
        ('order_point8', 8, 64, 1, 0, 'point', 0, order_variants),
        ('order_point64', 64, 64, 1, 0, 'point', 0, order_variants),
        ('order_snapshot64', 64, 64, 1, 0, 'snapshot', 0, order_variants),
        ('order_mixed64', 64, 64, 3, 1, 'point', 0, order_variants),
        ('paced100k64', 64, 64, 3, 1, 'point', 100_000, order_variants + control_variants),
    ]
    placement = [('sc', 'cut', 'background'), ('sc', 'cut', 'inline64')] + control_variants
    conditions += [
        ('placement_write8', 8, 4096, 0, 1, 'point', 0, placement),
        ('placement_write64', 64, 4096, 0, 1, 'point', 0, placement),
        ('placement_mixed64', 64, 4096, 3, 1, 'point', 0, placement),
    ]
    if args.edge_matrix:
        controls = [('release', 'arc_swap', 'background'), ('release', 'rwlock_arc', 'background')]
        background = [('release', 'cut', 'background'), ('edge', 'cut', 'background')] + controls
        inline = [('release', 'cut', 'inline64'), ('edge', 'cut', 'inline64')] + controls
        if args.partition_binary:
            background.insert(2, ('partition', 'cut', 'background'))
            inline.insert(2, ('partition', 'cut', 'inline64'))
        conditions = [
            ('edge_small_write8', 8, 4096, 0, 1, 'point', 0, inline),
            ('edge_sparse_write1024', 1024, 64, 0, 1, 'point', 0, inline),
            ('edge_mixed1024', 1024, 64, 3, 1, 'point', 0, background),
            ('edge_mixed16384', 16384, 64, 3, 1, 'point', 0, background),
            ('edge_conflicts64', 64, 64, 3, 4, 'point', 0, background),
            ('edge_conflicts1024', 1024, 64, 3, 4, 'point', 0, background),
        ]
    if args.smoke:
        conditions = [conditions[0]] if args.edge_matrix else [conditions[4], conditions[5], conditions[7]]
    conditions = random.Random(args.seed).sample(conditions, len(conditions))
    receipt['planned_conditions'] = [list(condition[:7]) for condition in conditions]
    write_json(args.out / 'receipt.json', receipt)
    rows = []
    start = time.monotonic()
    for repeat in range(args.repeats):
        for ci, (name, n, payload, readers, writers, query, rate, variants) in enumerate(conditions):
            # Two-variant cases alternate; four-variant cases rotate three of
            # four positions across the three repeats. Preserve the actual order.
            shift = (repeat + ci) % len(variants)
            ordered = variants[shift:] + variants[:shift]
            if ci % 2:
                ordered = list(reversed(ordered))
            for build, backend, placement in ordered:
                modes = ['throughput', 'latency'] if (ci + repeat) % 2 == 0 else ['latency', 'throughput']
                for mode in modes:
                    if time.monotonic() - start >= args.budget:
                        receipt['failure'] = 'budget exhausted; partial evidence retained'
                        write_json(args.out / 'receipt.json', receipt)
                        raise TimeoutError(receipt['failure'])
                    cmd = [str(binaries[build]), backend, str(n), str(payload), str(readers), str(writers),
                           query, mode, str(args.milliseconds), str(rate), placement]
                    before = resource.getrusage(resource.RUSAGE_CHILDREN)
                    wall = time.monotonic()
                    run = subprocess.run(cmd, cwd=REPO, text=True, capture_output=True, timeout=30)
                    after = resource.getrusage(resource.RUSAGE_CHILDREN)
                    record = {'repeat': repeat, 'condition': name, 'build': build, 'command': cmd,
                              'status': run.returncode, 'wall_s': time.monotonic() - wall,
                              'cpu_s': after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime,
                              'stdout_sha256': hashlib.sha256(run.stdout.encode()).hexdigest(),
                              'stderr': run.stderr[-4000:]}
                    receipt['runs'].append(record)
                    write_json(args.out / 'receipt.json', receipt)
                    if run.returncode:
                        raise RuntimeError(record)
                    decoded = [json.loads(line) for line in run.stdout.splitlines() if line.strip()]
                    if len(decoded) != 3 or not all(r['pin_ok'] and r['correct'] for r in decoded):
                        raise RuntimeError('missing roles, affinity failure or semantic failure')
                    expected_backend = ({'release': 'cut_release', 'edge': 'cut_edge_release',
                                         'partition': 'cut_partition_release', 'sc': 'cut'}[build]
                                        if backend == 'cut' else backend)
                    if not all(r['backend'] == expected_backend for r in decoded):
                        raise RuntimeError('binary-feature/backend identity mismatch')
                    writer = next(r for r in decoded if r['role'] == 'writer')
                    collector = next(r for r in decoded if r['role'] == 'collector')
                    completion_s = collector['lifecycle_wall_ns'] / 1e9
                    if completion_s <= 0:
                        raise RuntimeError('missing lifecycle completion interval')
                    for row in decoded:
                        rows.append(dict(repeat=repeat, condition=name, build=build,
                                         process_wall_s=record['wall_s'], process_cpu_s=record['cpu_s'],
                                         completed_writes_per_lifecycle_s=writer['operations'] / completion_s,
                                         **row))
                    write_csv(args.out / 'runs.csv', rows)
            print(json.dumps({'repeat': repeat, 'condition': name, 'rows': len(rows),
                              'elapsed_s': round(time.monotonic() - start, 3)}), flush=True)

    keys = ['condition', 'build', 'backend', 'keys', 'payload_bytes', 'readers', 'writers', 'query',
            'write_pattern', 'mode', 'offered_writes_per_s', 'collector_policy', 'role']
    metrics = ['operations', 'ops_per_s', 'elapsed_ns', 'attempts', 'failed', 'samples',
               'p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'pacing_skipped', 'collector_passes',
               'collector_ns', 'reclaimed_roots', 'reclaimed_entries', 'final_pending_roots',
               'final_pending_entries', 'final_drain_ns', 'max_pending_roots_observed',
               'max_retained_roots_observed', 'max_retained_entries_observed', 'phase_wall_ns',
               'domain_drop_ns', 'lifecycle_wall_ns', 'process_wall_s', 'process_cpu_s',
               'completed_writes_per_lifecycle_s']
    grouped = {}
    for row in rows:
        grouped.setdefault(tuple(row[k] for k in keys), []).append(row)
    summary = []
    for key, group in sorted(grouped.items()):
        if len(group) != args.repeats:
            raise RuntimeError('incomplete repeats')
        row = dict(zip(keys, key), repeats=len(group))
        for metric in metrics:
            values = [r[metric] for r in group if r[metric] is not None]
            if values and (len(values) != len(group) or not all(math.isfinite(v) for v in values)):
                raise RuntimeError(f'invalid metric: {metric}')
            for suffix, fn in [('median', statistics.median), ('min', min), ('max', max)]:
                row[f'{metric}_{suffix}'] = fn(values) if values else None
        summary.append(row)
    write_csv(args.out / 'summary.csv', summary)
    changed = [name for name, digest in receipt['source_sha256'].items() if sha(REPO / name) != digest]
    changed += [f'binary:{key}' for key, path in binaries.items() if sha(path) != receipt['binaries'][key]['sha256']]
    receipt.update(complete=not changed, elapsed_s=time.monotonic() - start,
                   raw_rows=len(rows), summary_rows=len(summary),
                   runs_sha256=sha(args.out / 'runs.csv'), summary_sha256=sha(args.out / 'summary.csv'))
    if changed:
        receipt['failure'] = {'source_or_binary_changed': changed}
    write_json(args.out / 'receipt.json', receipt)
    if changed:
        raise RuntimeError(receipt['failure'])
    print(json.dumps({'complete': True, 'rows': len(rows), 'seconds': receipt['elapsed_s']}))


if __name__ == '__main__':
    main()
