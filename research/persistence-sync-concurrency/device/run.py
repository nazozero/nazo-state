"""Reproducible filesystem controls; no engine or physical power-loss claim."""
import argparse
import csv
import fcntl
import hashlib
import json
import os
from pathlib import Path
import random
import statistics
import subprocess
import time

HERE = Path(__file__).resolve().parent
MODES = ['same_serial', 'same_parallel', 'split_serial', 'split_parallel']

def capture(argv):
    p = subprocess.run(argv, text=True, capture_output=True)
    return {'argv': argv, 'returncode': p.returncode, 'stdout': p.stdout, 'stderr': p.stderr}

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--binary', type=Path, default=HERE / 'sync_control')
    ap.add_argument('--cpus', default=','.join(str(c) for c in sorted(os.sched_getaffinity(0))[:4]))
    ap.add_argument('--repetitions', type=int, default=5)
    ap.add_argument('--count', type=int, default=1024)
    ap.add_argument('--workers', default='1,4')
    ap.add_argument('--sizes', default='64,4096')
    ap.add_argument('--modes', default=','.join(MODES))
    ap.add_argument('--timed', type=int, choices=[0, 1], default=1)
    ap.add_argument('--timeout', type=int, default=300)
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = ap.parse_args()
    args.out = args.out.resolve()
    args.binary = args.binary.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    cpus = [int(c) for c in args.cpus.split(',')]
    if not set(cpus).issubset(os.sched_getaffinity(0)):
        raise ValueError('requested CPUs outside affinity')
    specs = [(r, w, s, m) for r in range(args.repetitions)
             for w in map(int, args.workers.split(','))
             for s in map(int, args.sizes.split(','))
             for m in args.modes.split(',')]
    random.Random(0x490064).shuffle(specs)
    (args.out / 'plan.json').write_text(json.dumps(specs, indent=2))
    env = {'created_utc': time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime()),
           'arguments': {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()},
           'affinity': sorted(os.sched_getaffinity(0)),
           'binary_sha256': hashlib.sha256(args.binary.read_bytes()).hexdigest(),
           'source_sha256': hashlib.sha256((HERE / 'sync_control.c').read_bytes()).hexdigest(),
           'runner_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
           'findmnt': capture(['findmnt', '-J', '-T', str(args.out), '-o', 'TARGET,SOURCE,FSTYPE,OPTIONS']),
           'uname': capture(['uname', '-a']),
           'cpu_topology': capture(['lscpu', '-J']),
           'physical_exclusivity': 'unknown', 'device_power_loss': 'not tested'}
    (args.out / 'environment.json').write_text(json.dumps(env, indent=2))
    rows = []
    for pos, (rep, workers, size, mode) in enumerate(specs):
        label = f'{pos:03d}-r{rep}-w{workers}-s{size}-{mode}'
        argv = [str(args.binary), mode, str(args.out / label), str(workers), str(size), str(args.count), args.cpus, str(args.timed)]
        record = {'rep': rep, 'id': label, 'argv': argv}
        with args.lock.open('a') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            record['start_utc_ns'] = time.time_ns()
            try:
                p = subprocess.run(argv, text=True, capture_output=True, timeout=args.timeout)
                record.update(returncode=p.returncode, stdout=p.stdout, stderr=p.stderr)
            except subprocess.TimeoutExpired as exc:
                record.update(returncode=None, error=str(exc))
                (args.out / f'{label}.json').write_text(json.dumps(record, indent=2))
                raise
            finally:
                record['end_utc_ns'] = time.time_ns()
        (args.out / f'{label}.json').write_text(json.dumps(record, indent=2))
        if p.returncode:
            raise RuntimeError(f'{label} failed; receipt retained')
        row = json.loads(p.stdout)
        row.update(rep=rep, id=label)
        rows.append(row)
        print(f'{pos+1}/{len(specs)} {label} {row["ops_s"]:.1f} ops/s', flush=True)
        with (args.out / 'rows.jsonl').open('a') as f:
            f.write(json.dumps(row) + '\n')
    with (args.out / 'rows.csv').open('w', newline='') as f:
        writer = csv.DictWriter(f, fieldnames=list(rows[0]))
        writer.writeheader(); writer.writerows(rows)
    pairs = []
    for workers in sorted({r['workers'] for r in rows}):
        for size in sorted({r['payload'] for r in rows}):
            d = {(r['rep'], r['mode']): r for r in rows if r['workers'] == workers and r['payload'] == size}
            for num, den in [('same_parallel', 'same_serial'), ('split_parallel', 'split_serial'), ('split_parallel', 'same_parallel')]:
                if any((r, num) not in d or (r, den) not in d for r in range(args.repetitions)):
                    continue
                ratios = [d[r, num]['ops_s'] / d[r, den]['ops_s'] for r in range(args.repetitions)]
                pairs.append({'workers': workers, 'payload': size, 'ratio': f'{num}/{den}',
                              'per_rep': ratios, 'median': statistics.median(ratios),
                              'min': min(ratios), 'max': max(ratios),
                              'numerator_faster': sum(x > 1 for x in ratios)})
    (args.out / 'pairs.json').write_text(json.dumps(pairs, indent=2))
    print(json.dumps(pairs, indent=2))

if __name__ == '__main__':
    main()
