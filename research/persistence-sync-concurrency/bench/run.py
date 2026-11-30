"""Fixed-work paired engine matrix. Each adjacent paired block holds the lock."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import random
import statistics
import subprocess
import time

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--baseline-build', type=Path, required=True)
    ap.add_argument('--candidate-build', type=Path, required=True)
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--variants', default='baseline,candidate,kevy')
    ap.add_argument('--works', default='changing_write,mixed50,mixed_tx')
    ap.add_argument('--threads', default='1,4')
    ap.add_argument('--payloads', default='64,4096')
    ap.add_argument('--passes', default='throughput,latency')
    ap.add_argument('--repetitions', type=int, default=3)
    ap.add_argument('--operations', type=int, default=4096)
    ap.add_argument('--stop-mode', choices=['fixed', 'keep-callers'], default='fixed')
    ap.add_argument('--keys', type=int, default=1024)
    ap.add_argument('--shards', type=int, default=256)
    ap.add_argument('--seed', type=int, default=490064)
    ap.add_argument('--cpus', help='comma-separated CPUs; default is visible affinity up to max requested threads')
    ap.add_argument('--timeout', type=int, default=1800)
    ap.add_argument('--lock', type=Path, default=Path('/tmp/nazo-state-round5-timing.lock'))
    args = ap.parse_args()
    args.out = args.out.resolve(); args.out.mkdir(parents=True, exist_ok=False)
    runner_source = Path(__file__).read_bytes()
    (args.out / 'run-source.py').write_bytes(runner_source)
    if args.stop_mode == 'keep-callers' and args.passes != 'latency':
        raise ValueError('keep-callers is a tail-only latency pass')
    max_threads = max(map(int, args.threads.split(',')))
    cpus = [int(x) for x in args.cpus.split(',')] if args.cpus else sorted(os.sched_getaffinity(0))[:max_threads]
    args.cpus = ','.join(map(str, cpus))
    if len(cpus) < max_threads:
        raise ValueError('not enough visible CPUs for requested maximum threads')
    if not set(cpus).issubset(os.sched_getaffinity(0)):
        raise ValueError('requested CPU set is unavailable')
    identities = {}
    for variant, build in [('baseline', args.baseline_build), ('candidate', args.candidate_build), ('kevy', args.baseline_build)]:
        receipt = json.loads((build / 'build.json').read_text())
        binary = Path(receipt['binary'])
        if hashlib.sha256(binary.read_bytes()).hexdigest() != receipt['binary_sha256']:
            raise ValueError(f'{variant} binary changed since build')
        identities[variant] = receipt
    for name in ['Cargo.toml', 'Cargo.lock', 'main.rs']:
        key = 'research/persistence-sync-concurrency/bench/' + name
        if identities['baseline']['source_files'][key] != identities['candidate']['source_files'][key]:
            raise ValueError(f'baseline/candidate harness differs: {name}')
    for key in ['rustc', 'build_environment']:
        if identities['baseline'].get(key) != identities['candidate'].get(key):
            raise ValueError(f'baseline/candidate build configuration differs: {key}')
    blocks = [{'rep': r, 'work': w, 'threads': t, 'payload': s, 'pass': p, 'seed': args.seed+r}
              for r in range(args.repetitions) for w in args.works.split(',')
              for t in map(int, args.threads.split(',')) for s in map(int, args.payloads.split(','))
              for p in args.passes.split(',')]
    random.Random(args.seed).shuffle(blocks)
    specs = []
    for block_id, block in enumerate(blocks):
        variants = [v for v in args.variants.split(',') if not (v == 'kevy' and block['work'] == 'mixed_tx')]
        if not variants:
            continue
        rotate = block['rep'] % len(variants)
        variants = variants[rotate:] + variants[:rotate]
        for order, variant in enumerate(variants):
            specs.append({**block, 'block': block_id, 'within_block': order, 'variant': variant})
    (args.out / 'plan.json').write_text(json.dumps(specs, indent=2))
    (args.out / 'builds.json').write_text(json.dumps(identities, indent=2))
    mount = subprocess.run(['findmnt', '-J', '-T', str(args.out), '-o', 'TARGET,SOURCE,FSTYPE,OPTIONS'], capture_output=True, text=True)
    env = {'arguments': {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()},
           'affinity': sorted(os.sched_getaffinity(0)), 'findmnt': mount.stdout,
           'uname': subprocess.check_output(['uname', '-a'], text=True),
           'runner_sha256': hashlib.sha256(runner_source).hexdigest(),
           'physical_exclusivity': 'unknown', 'power_loss': 'not tested'}
    (args.out / 'environment.json').write_text(json.dumps(env, indent=2))
    data = args.out / 'data'; data.mkdir()
    rows = []
    lock = args.lock.open('a')
    active_block = None
    for n, spec in enumerate(specs):
        v = spec['variant']
        label = f'{n:04d}-r{spec["rep"]}-{v}-{spec["work"]}-t{spec["threads"]}-s{spec["payload"]}-{spec["pass"]}'
        command = [identities[v]['binary'], '--engine', 'kevy' if v == 'kevy' else 'nazo',
                   '--threads', str(spec['threads']), '--payload', str(spec['payload']), '--work', spec['work'],
                   '--pass', spec['pass'], '--operations', str(args.operations), '--keys', str(args.keys),
                   '--stop-mode', args.stop_mode,
                   '--seed', str(spec['seed']), '--shards', str(args.shards), '--directory', str(data / label), '--cpus', args.cpus]
        rec = {'id': label, 'spec': spec, 'argv': command, 'binary_sha256': identities[v]['binary_sha256']}
        if spec['block'] != active_block:
            if active_block is not None:
                fcntl.flock(lock, fcntl.LOCK_UN)
            fcntl.flock(lock, fcntl.LOCK_EX)
            active_block = spec['block']
        rec['start_utc_ns'] = time.time_ns()
        if hashlib.sha256(Path(command[0]).read_bytes()).hexdigest() != rec['binary_sha256']:
            rec.update(returncode=None, error='executable changed since build receipt', incomplete=True)
            (args.out / (label + '.json')).write_text(json.dumps(rec, indent=2))
            raise RuntimeError(f'{label}: executable identity changed')
        try:
            result = subprocess.run(command, capture_output=True, text=True, timeout=args.timeout,
                                    preexec_fn=lambda: os.sched_setaffinity(0, cpus))
            rec.update(returncode=result.returncode, stdout=result.stdout, stderr=result.stderr)
        except subprocess.TimeoutExpired as exc:
            def partial(value):
                return value.decode(errors='replace') if isinstance(value, bytes) else value
            rec.update(returncode=None, error=str(exc), end_utc_ns=time.time_ns(), incomplete=True,
                       stdout=partial(exc.stdout), stderr=partial(exc.stderr))
            (args.out / (label + '.json')).write_text(json.dumps(rec, indent=2))
            raise
        rec['end_utc_ns'] = time.time_ns()
        (args.out / (label + '.json')).write_text(json.dumps(rec, indent=2))
        if result.returncode:
            raise RuntimeError(f'{label} failed; receipt and failed data retained')
        measured = json.loads(result.stdout)
        if not measured['data_valid']:
            raise RuntimeError(f'{label} invalid')
        row = {'id': label, **spec, **measured}
        rows.append(row)
        with (args.out / 'rows.jsonl').open('a') as f:
            f.write(json.dumps(row) + '\n')
        print(f'{n+1}/{len(specs)} {label} {row["ops_s"]:.1f} ops/s {row["cpu_ns_op"]:.1f} cpu ns/op', flush=True)
        if spec['pass'] == 'latency':
            populations = {role: {boundary: {'samples': entry[boundary]['samples'],
                                             'p999_ns': entry[boundary]['p999_ns'],
                                             'p999_qualified': entry[boundary]['samples'] >= 100000}
                                  for boundary in ['request', 'api']}
                           for role, entry in row['roles'].items() if entry['operations'] > 0}
            print('ROLE_QUALIFICATION ' + label + ' ' + json.dumps(populations), flush=True)
    fcntl.flock(lock, fcntl.LOCK_UN)
    lock.close()
    pairs = []
    for work in args.works.split(','):
        for threads in map(int, args.threads.split(',')):
            for payload in map(int, args.payloads.split(',')):
                for pass_name in args.passes.split(','):
                    d = {(r['rep'], r['variant']): r for r in rows
                         if (r['work'], r['threads'], r['payload'], r['pass']) == (work, threads, payload, pass_name)}
                    for numerator, denominator in [('candidate', 'baseline'), ('candidate', 'kevy'), ('baseline', 'kevy')]:
                        if any((rep, side) not in d for rep in range(args.repetitions) for side in [numerator, denominator]):
                            continue
                        m = {}
                        for metric in ['ops_s', 'cpu_ns_op', 'worker_cpu_ns_op']:
                            values = [d[rep, numerator][metric] / d[rep, denominator][metric] for rep in range(args.repetitions)]
                            m[metric] = {'per_rep': values, 'median': statistics.median(values), 'min': min(values), 'max': max(values)}
                        for metric in ['rss_kib', 'pss_kib']:
                            values = []
                            for rep in range(args.repetitions):
                                a = d[rep, numerator]['sampled_peak'][metric]
                                b = d[rep, denominator]['sampled_peak'][metric]
                                if a is not None and b is not None and b > 0:
                                    values.append(a / b)
                            m['sampled_peak.' + metric] = {'valid_repetitions': len(values), 'per_rep': values,
                                'median': statistics.median(values) if values else None,
                                'min': min(values) if values else None, 'max': max(values) if values else None}
                        for role in ['read', 'write', 'transaction']:
                            for boundary in ['request', 'api']:
                                for metric in ['p95_ns', 'p99_ns', 'p999_ns']:
                                    values = []
                                    for rep in range(args.repetitions):
                                        a = d[rep, numerator]['roles'][role][boundary][metric]
                                        b = d[rep, denominator]['roles'][role][boundary][metric]
                                        if a is not None and b is not None:
                                            values.append(a / b)
                                    m[f'{role}.{boundary}.{metric}'] = {'valid_repetitions': len(values), 'per_rep': values,
                                        'median': statistics.median(values) if values else None,
                                        'min': min(values) if values else None, 'max': max(values) if values else None}
                        pairs.append({'work': work, 'threads': threads, 'payload': payload, 'pass': pass_name,
                                      'ratio': numerator + '/' + denominator, 'metrics': m})
    (args.out / 'pairs.json').write_text(json.dumps(pairs, indent=2))
    print(f'Finished {len(rows)}/{len(specs)} processes; paired results in {args.out / "pairs.json"}')

if __name__ == '__main__':
    main()
