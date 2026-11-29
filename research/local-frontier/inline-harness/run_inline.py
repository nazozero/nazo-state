#!/usr/bin/env python3
"""Six-condition inline followup; only run after code review and source freeze."""

import argparse
import csv
import hashlib
import json
from pathlib import Path
import random
import resource
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parent
BASE = ROOT.parent
REPO = BASE.parents[1]
sys.path.insert(0, str(BASE / 'scripts'))
from run_campaign import capture, digest, hardware, summarize, write_json


def source_paths():
    files = []
    for directory in (ROOT, BASE / 'inline-prototype'):
        files.extend(p for p in directory.rglob('*') if p.is_file()
                     and 'target' not in p.parts and 'results' not in p.parts
                     and '__pycache__' not in p.parts)
    files += [BASE / 'scripts/run_campaign.py',
              BASE / 'prototype/Cargo.toml', BASE / 'prototype/Cargo.lock',
              BASE / 'prototype/src/lib.rs', BASE / 'prototype/src/bin/bench.rs',
              BASE / 'EXPERIMENTS.md', REPO / 'Cargo.toml', REPO / 'Cargo.lock']
    files += sorted((REPO / 'src').glob('*.rs'))
    return sorted(set(files))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/bench-inline')
    parser.add_argument('--rustc', type=Path, required=True)
    parser.add_argument('--out', type=Path, default=ROOT / 'results/campaign')
    parser.add_argument('--milliseconds', type=int, default=400)
    parser.add_argument('--repeats', type=int, default=3)
    parser.add_argument('--budget', type=int, default=90)
    parser.add_argument('--seed', type=int, default=330602)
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
        ('read7_hot1024', 1024, 64, 7, 0, 'hot', 'point'),
        ('read1024', 1024, 64, 3, 0, 'disjoint', 'point'),
        ('disjoint4_1024', 1024, 64, 0, 4, 'disjoint', 'point'),
        ('mixed3r4w_disjoint', 1024, 64, 3, 4, 'disjoint', 'point'),
        ('hot4_1024', 1024, 64, 0, 4, 'hot', 'point'),
        ('pair_hot', 1024, 64, 3, 4, 'hot', 'pair'),
    ]
    conditions = random.Random(args.seed).sample(conditions, len(conditions))
    backends = ['baseline', 'scoped', 'inline']
    manifest = {str(p.relative_to(REPO)): digest(p) for p in source_paths()}
    paths = list(manifest)
    subprocess.run(['git', 'ls-files', '--error-unmatch', '--', *paths],
                   cwd=REPO, check=True, stdout=subprocess.DEVNULL)
    changed = capture(['git', 'diff', '--name-only', 'HEAD', '--', *paths])
    if changed:
        parser.error(f'freeze executable source before the campaign: {changed}')
    receipt = {
        'scope': 'round-six targeted inline scoped permission followup',
        'source_commit': capture(['git', 'rev-parse', 'HEAD']),
        'source_status': capture(['git', 'status', '--short']),
        'source_sha256': manifest, 'compiler': compiler,
        'binary': str(binary), 'binary_sha256': digest(binary),
        'hardware': hardware(), 'conditions': conditions, 'backends': backends,
        'settings': {**{k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()}, 'smoke': False},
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
