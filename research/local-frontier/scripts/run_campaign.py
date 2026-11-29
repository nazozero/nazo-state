#!/usr/bin/env python3
"""Run an already-built local-frontier benchmark; preserve every admitted run."""

import argparse
import csv
import ctypes
import hashlib
import json
import math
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


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def capture(command):
    return subprocess.check_output(command, cwd=REPO, text=True).strip()


def write_json(path, value):
    path.write_text(json.dumps(value, sort_keys=True, indent=2) + '\n')


def hardware():
    pmu = {'available': False, 'reason': 'unsupported architecture'}
    if platform.machine() == 'x86_64':
        attributes = ctypes.create_string_buffer(128)
        struct.pack_into('IIQ', attributes, 0, 0, 128, 0)
        struct.pack_into('Q', attributes, 40, (1 << 5) | (1 << 6))
        libc = ctypes.CDLL(None, use_errno=True)
        result = libc.syscall(298, ctypes.byref(attributes), 0, -1, -1, 0)
        error = ctypes.get_errno()
        pmu = {'available': result >= 0, 'event': 'cycles/self/exclude_kernel+hv',
               'errno': error if result < 0 else 0,
               'reason': os.strerror(error) if result < 0 else None}
        if result >= 0:
            os.close(result)
    return {
        'recorded_utc': time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()),
        'kernel': platform.platform(),
        'cpuinfo_first': Path('/proc/cpuinfo').read_text().split('\n\n')[0],
        'affinity': sorted(os.sched_getaffinity(0)),
        'sysfs_topology_present': Path('/sys/devices/system/cpu/possible').exists(),
        'cpu_max': Path('/sys/fs/cgroup/cpu.max').read_text()
        if Path('/sys/fs/cgroup/cpu.max').exists() else None,
        'pmu': pmu,
        'physical_exclusivity_verified': False,
        'numa_placement_verified': False,
    }


def source_paths():
    files = [p for root in (ROOT / 'prototype', ROOT / 'scripts')
             for p in sorted(root.rglob('*')) if p.is_file()
             and 'target' not in p.parts and '__pycache__' not in p.parts]
    files += sorted((REPO / 'src').glob('*.rs'))
    files += [ROOT / 'EXPERIMENTS.md', REPO / 'Cargo.toml', REPO / 'Cargo.lock']
    return sorted(set(files))


def summarize(records):
    groups = {}
    for record in records:
        for row in record['rows']:
            key = (record['condition'], row['backend'], row['mode'], row['role'])
            augmented = dict(row, process_cpu_s=record['cpu_s'],
                             process_wall_s=record['wall_s'])
            groups.setdefault(key, []).append(augmented)
    summaries = []
    for key, rows in sorted(groups.items()):
        result = dict(zip(('condition', 'backend', 'mode', 'role'), key), repeats=len(rows))
        for field in rows[0]:
            values = [r[field] for r in rows]
            if all(v is None or isinstance(v, (int, float)) and not isinstance(v, bool)
                   for v in values):
                present = [v for v in values if v is not None]
                if present and (len(present) != len(values)
                                or not all(math.isfinite(v) for v in present)):
                    raise ValueError(f'partial or nonfinite numeric field: {field}')
                for suffix, operation in [('median', statistics.median), ('min', min), ('max', max)]:
                    result[f'{field}_{suffix}'] = operation(present) if present else None
        summaries.append(result)
    return summaries


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'prototype/target/release/bench')
    parser.add_argument('--rustc', type=Path, required=True)
    parser.add_argument('--out', type=Path, default=ROOT / 'results/campaign')
    parser.add_argument('--milliseconds', type=int, default=400)
    parser.add_argument('--repeats', type=int, default=3)
    parser.add_argument('--budget', type=int, default=240)
    parser.add_argument('--seed', type=int, default=330601)
    parser.add_argument('--smoke', action='store_true')
    args = parser.parse_args()
    if args.out.exists() and any(args.out.iterdir()):
        parser.error('output directory is nonempty; preserve the previous evidence')
    args.out.mkdir(parents=True, exist_ok=True)
    binary = args.binary.resolve()
    compiler = capture([str(args.rustc.resolve()), '-Vv'])
    if not compiler.startswith('rustc 1.100.0 '):
        parser.error('the frozen experiment requires exact Rust 1.100.0')

    # Each tuple is name, keys, bytes, readers, writers, write pattern, operation.
    # This matrix is deliberately targeted, not all pairwise combinations.
    conditions = [
        ('read64', 64, 64, 1, 0, 'disjoint', 'point'),
        ('read1024', 1024, 64, 3, 0, 'disjoint', 'point'),
        ('read7_hot1024', 1024, 64, 7, 0, 'hot', 'point'),
        ('write1_1024', 1024, 64, 0, 1, 'disjoint', 'point'),
        ('disjoint4_64', 64, 64, 0, 4, 'disjoint', 'point'),
        ('disjoint4_1024', 1024, 64, 0, 4, 'disjoint', 'point'),
        ('hot4_1024', 1024, 64, 0, 4, 'hot', 'point'),
        ('mixed3r4w_disjoint', 1024, 64, 3, 4, 'disjoint', 'point'),
        ('mixed3r4w_large', 16384, 64, 3, 4, 'disjoint', 'point'),
        ('mixed3r4w_hot', 1024, 64, 3, 4, 'hot', 'point'),
        ('mixed3r4w_90hot', 1024, 64, 3, 4, 'mixed', 'point'),
        ('native4k_disjoint', 1024, 4096, 3, 4, 'disjoint', 'point'),
        ('pair_disjoint', 1024, 64, 3, 4, 'disjoint', 'pair'),
        ('pair_hot', 1024, 64, 3, 4, 'hot', 'pair'),
    ]
    if args.smoke:
        conditions = [condition for condition in conditions
                      if condition[0] in ('read64', 'mixed3r4w_disjoint', 'pair_hot')]
    conditions = random.Random(args.seed).sample(conditions, len(conditions))
    backends = ['candidate', 'scoped', 'same_layout_lock', 'baseline']
    manifest = {str(p.relative_to(REPO)): digest(p) for p in source_paths()}
    if not args.smoke:
        paths = list(manifest)
        subprocess.run(['git', 'ls-files', '--error-unmatch', '--', *paths],
                       cwd=REPO, check=True, stdout=subprocess.DEVNULL)
        changed = capture(['git', 'diff', '--name-only', 'HEAD', '--', *paths])
        if changed:
            parser.error(f'freeze executable source before the full campaign: {changed}')
    receipt = {
        'scope': 'round-six exploratory native ordinary-operation experiment',
        'source_commit': capture(['git', 'rev-parse', 'HEAD']),
        'source_status': capture(['git', 'status', '--short']),
        'source_sha256': manifest, 'compiler': compiler,
        'binary': str(binary), 'binary_sha256': digest(binary),
        'hardware': hardware(), 'conditions': conditions,
        'settings': {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()},
        'complete': False, 'completed_processes': 0,
        'quantiles': 'pool workers within each run only; median/min/max across runs',
        'raw_format': 'one process per JSONL line including exact stdout and process metadata; parsed rows are derived',
    }
    write_json(args.out / 'receipt.json', receipt)
    started = time.monotonic()
    records = []
    try:
        with (args.out / 'raw.jsonl').open('w') as raw:
            for repeat in range(args.repeats):
                for ci, condition in enumerate(conditions):
                    name, keys, payload, readers, writers, pattern, operation = condition
                    shift = (repeat + ci) % len(backends)
                    variants = backends[shift:] + backends[:shift]
                    if ci % 2:
                        variants.reverse()
                    for backend in variants:
                        modes = ['throughput', 'latency']
                        if (ci + repeat) % 2:
                            modes.reverse()
                        for mode in modes:
                            if time.monotonic() - started >= args.budget:
                                raise TimeoutError('campaign budget exhausted')
                            command = [str(binary), backend, str(keys), str(payload),
                                       str(readers), str(writers), pattern, operation,
                                       mode, str(args.milliseconds)]
                            before = resource.getrusage(resource.RUSAGE_CHILDREN)
                            began = time.monotonic()
                            child = subprocess.run(command, cwd=REPO, capture_output=True,
                                                   text=True, timeout=30)
                            after = resource.getrusage(resource.RUSAGE_CHILDREN)
                            record = {'index': len(records), 'repeat': repeat, 'condition': name,
                                      'command': command, 'status': child.returncode,
                                      'wall_s': time.monotonic() - began,
                                      'cpu_s': after.ru_utime + after.ru_stime
                                      - before.ru_utime - before.ru_stime,
                                      'stdout': child.stdout, 'stderr': child.stderr,
                                      'stdout_sha256': hashlib.sha256(child.stdout.encode()).hexdigest()}
                            record['rows'] = [json.loads(line) for line in child.stdout.splitlines()
                                              if line.strip()] if child.returncode == 0 else []
                            stored = {key: value for key, value in record.items() if key != 'rows'}
                            raw.write(json.dumps(stored, sort_keys=True, separators=(',', ':')) + '\n')
                            raw.flush()
                            records.append(record)
                            receipt['completed_processes'] = len(records)
                            write_json(args.out / 'receipt.json', receipt)
                            if child.returncode != 0:
                                raise RuntimeError(f'child {record["index"]} failed: {child.stderr}')
                            rows = record['rows']
                            if len(rows) != 3 or {r['role'] for r in rows} != {'reader', 'writer', 'lifecycle'}:
                                raise ValueError('child omitted a required role')
                            if not all(r['correct'] and r['pin_ok'] and r['backend'] == backend
                                       and r['mode'] == mode for r in rows):
                                raise ValueError('semantic, affinity or variant admission failure')
                    print(json.dumps({'repeat': repeat, 'condition': name,
                                      'processes': len(records),
                                      'elapsed_s': round(time.monotonic() - started, 3)}), flush=True)
        summaries = summarize(records)
        if any(r['repeats'] != args.repeats for r in summaries):
            raise ValueError('incomplete or duplicated condition repetition')
        with (args.out / 'summary.csv').open('w', newline='') as output:
            fields = list(summaries[0])
            writer = csv.DictWriter(output, fieldnames=fields)
            writer.writeheader()
            writer.writerows(summaries)
        changed = [path for path, expected in manifest.items() if digest(REPO / path) != expected]
        if changed or digest(binary) != receipt['binary_sha256']:
            raise ValueError(f'executable source or binary changed: {changed}')
        receipt.update(complete=True, raw_sha256=digest(args.out / 'raw.jsonl'),
                       summary_sha256=digest(args.out / 'summary.csv'),
                       summary_rows=len(summaries))
    except BaseException as error:
        receipt['failure'] = f'{type(error).__name__}: {error}'
        raise
    finally:
        receipt['elapsed_s'] = time.monotonic() - started
        write_json(args.out / 'receipt.json', receipt)
    print(json.dumps({'complete': True, 'processes': len(records),
                      'elapsed_s': receipt['elapsed_s']}), flush=True)


if __name__ == '__main__':
    main()
