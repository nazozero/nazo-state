#!/usr/bin/env python3
"""Run only a frozen native lifetime binary; keep compact complete evidence."""

import argparse
import csv
import ctypes
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import resource
import statistics
import struct
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def capture(command, cwd=REPO):
    return subprocess.check_output(command, cwd=cwd, text=True).strip()


def hardware():
    cpuinfo = Path('/proc/cpuinfo').read_text().split('\n\n')[0]
    attr = ctypes.create_string_buffer(128)
    struct.pack_into('IIQ', attr, 0, 0, 128, 0)
    struct.pack_into('Q', attr, 40, (1 << 5) | (1 << 6))
    libc = ctypes.CDLL(None, use_errno=True)
    fd = libc.syscall(298, ctypes.byref(attr), 0, -1, -1, 0)
    errno = ctypes.get_errno()
    if fd >= 0:
        os.close(fd)
    return {
        'recorded_utc': time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()),
        'cpuinfo_first_processor': cpuinfo,
        'affinity': sorted(os.sched_getaffinity(0)),
        'kernel': platform.platform(),
        'cpu_sysfs_available': Path('/sys/devices/system/cpu/possible').exists(),
        'cpu_max': Path('/sys/fs/cgroup/cpu.max').read_text() if Path('/sys/fs/cgroup/cpu.max').exists() else None,
        'pmu': {'event': 'cycles, self-only, exclude_kernel, exclude_hv',
                'syscall': 298, 'fd_nonnegative': fd >= 0,
                'errno': errno if fd < 0 else 0,
                'error': os.strerror(errno) if fd < 0 else None},
        'physical_exclusivity_verified': False,
    }


def write_json(path, value):
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + '\n')


def write_csv(path, rows):
    if rows:
        with path.open('w', newline='') as file:
            writer = csv.DictWriter(file, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'prototype/target/release/bench')
    parser.add_argument('--out', type=Path, default=ROOT / 'results')
    parser.add_argument('--repeats', type=int, default=3)
    parser.add_argument('--milliseconds', type=int, default=180)
    parser.add_argument('--budget', type=int, default=300)
    parser.add_argument('--seed', type=int, default=3305)
    parser.add_argument('--smoke', action='store_true')
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    binary = args.binary.resolve()
    source_paths = [p for parent in (ROOT / 'prototype', ROOT / 'scripts')
                    for p in sorted(parent.rglob('*')) if p.is_file()
                    and 'target' not in p.parts and '__pycache__' not in p.parts]
    source_paths += [ROOT / 'EXPERIMENTS.md']
    status = capture(['git', 'status', '--short'])
    receipt = {
        'scope': 'exploratory x86_64 guest; no physical exclusivity or PMU claim',
        'source_commit': capture(['git', 'rev-parse', 'HEAD']),
        'source_status': status,
        'compiler': capture(['/home/agent/.cargo/bin/rustc', '+1.100.0', '-Vv']),
        'binary_sha256': sha(binary),
        'source_sha256': {str(p.relative_to(REPO)): sha(p) for p in source_paths},
        'settings': {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()},
        'hardware': hardware(),
        'timing': 'separate unsampled throughput and sampled-latency processes; per-thread clock overhead included only in latency samples; fixed-duration windows',
        'aggregation': 'median/min/max of per-run fields; latency sample pools within a run only, never across repeats',
        'runs': [], 'complete': False,
    }
    write_json(args.out / 'campaign-receipt.json', receipt)

    # Complete-path discrimination first, not a blind Cartesian product.
    # (keys, bytes, readers, writers, query)
    conditions = []
    for n in (8, 64, 1024):
        for payload in (64, 4096):
            conditions += [(n, payload, 1, 0, 'point'),
                           (n, payload, 1, 0, 'snapshot'),
                           (n, payload, 0, 1, 'point'),
                           (n, payload, 3, 1, 'point')]
    for writers in (2, 4):
        for n in (8, 64, 1024):
            conditions += [(n, 64, 3, writers, 'point')]
    conditions += [(64, 64, 3, 1, 'snapshot'),
                   (64, 4096, 3, 4, 'point')]
    if args.smoke:
        conditions = [(8, 64, 1, 0, 'point'), (8, 64, 3, 1, 'point'),
                      (64, 64, 3, 4, 'point')]

    backends = ['cut', 'arc_swap', 'rwlock_arc']
    modes = ['throughput', 'latency']
    rng = random.Random(args.seed)
    conditions = rng.sample(conditions, len(conditions))
    rows = []
    start = time.monotonic()
    for repeat in range(args.repeats):
        for ci, condition in enumerate(conditions):
            # Three repetitions rotate each variant through each order position.
            order = backends[(ci + repeat) % 3:] + backends[:(ci + repeat) % 3]
            if ci % 2:
                order = list(reversed(order))
            for backend in order:
                for mode in modes if (ci + repeat) % 2 == 0 else reversed(modes):
                    if time.monotonic() - start >= args.budget:
                        receipt['failure'] = 'campaign budget exhausted; all partial evidence retained'
                        write_json(args.out / 'campaign-receipt.json', receipt)
                        raise TimeoutError(receipt['failure'])
                    n, payload, readers, writers, query = condition
                    cmd = [str(binary), backend, str(n), str(payload), str(readers),
                           str(writers), query, mode, str(args.milliseconds)]
                    before = resource.getrusage(resource.RUSAGE_CHILDREN)
                    t = time.monotonic()
                    run = subprocess.run(cmd, cwd=REPO, text=True, capture_output=True, timeout=30)
                    after = resource.getrusage(resource.RUSAGE_CHILDREN)
                    entry = {'repeat': repeat, 'condition_index': ci,
                             'command': cmd, 'status': run.returncode,
                             'wall_s': time.monotonic() - t,
                             'child_cpu_s': after.ru_utime + after.ru_stime - before.ru_utime - before.ru_stime,
                             'stdout_sha256': hashlib.sha256(run.stdout.encode()).hexdigest(),
                             'stderr': run.stderr[-4000:]}
                    receipt['runs'].append(entry)
                    write_json(args.out / 'campaign-receipt.json', receipt)
                    if run.returncode:
                        raise RuntimeError(entry)
                    new = [json.loads(line) for line in run.stdout.splitlines() if line.strip()]
                    if not new or not all(r['pin_ok'] for r in new):
                        raise RuntimeError('missing output or affinity failure')
                    if not all(r['correct'] for r in new):
                        raise RuntimeError('benchmark semantic check failed')
                    rows.extend(dict(repeat=repeat, **row) for row in new)
                    write_csv(args.out / 'runs.csv', rows)
            print(json.dumps({'repeat': repeat, 'condition': condition,
                              'rows': len(rows), 'elapsed_s': round(time.monotonic() - start, 3)}), flush=True)

    keys = ['backend', 'keys', 'payload_bytes', 'readers', 'writers', 'query', 'write_pattern', 'mode', 'role']
    groups = {}
    for row in rows:
        groups.setdefault(tuple(row[k] for k in keys), []).append(row)
    summary = []
    metrics = ['operations', 'ops_per_s', 'elapsed_ns', 'attempts', 'failed', 'samples',
               'p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'collector_passes',
               'collector_ns', 'reclaimed_roots', 'reclaimed_entries',
               'final_pending_roots', 'final_pending_entries', 'final_drain_ns']
    for key, group in sorted(groups.items()):
        row = dict(zip(keys, key))
        row['repeats'] = len(group)
        if len(group) != args.repeats:
            raise RuntimeError('missing or duplicated repeats')
        for metric in metrics:
            values = [r[metric] for r in group if r[metric] is not None]
            if values and len(values) != len(group):
                raise RuntimeError(f'mixed sampled/unsampled field {metric}')
            for suffix, fn in [('median', statistics.median), ('min', min), ('max', max)]:
                row[f'{metric}_{suffix}'] = fn(values) if values else None
        summary.append(row)
    write_csv(args.out / 'summary.csv', summary)
    receipt.update(complete=True, elapsed_s=time.monotonic() - start,
                   raw_rows=len(rows), summary_rows=len(summary),
                   runs_sha256=sha(args.out / 'runs.csv'),
                   summary_sha256=sha(args.out / 'summary.csv'))
    # A concurrent edit invalidates identity; do not assign old timing to new code.
    changed = [name for name, value in receipt['source_sha256'].items()
               if sha(REPO / name) != value]
    if changed or sha(binary) != receipt['binary_sha256']:
        receipt['complete'] = False
        receipt['failure'] = {'source_or_binary_changed_during_campaign': changed}
        write_json(args.out / 'campaign-receipt.json', receipt)
        raise RuntimeError(receipt['failure'])
    write_json(args.out / 'campaign-receipt.json', receipt)
    print(json.dumps({'complete': True, 'rows': len(rows), 'seconds': receipt['elapsed_s']}))


if __name__ == '__main__':
    main()
