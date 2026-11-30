"""Preregister or run one independently qualified P99.9 population per Nazo cell."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import random
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ACTIVE = {'changing_write': ['write'], 'mixed50': ['read', 'write'], 'mixed_tx': ['read', 'write', 'transaction']}
DENOMINATOR = {'changing_write': 1, 'mixed50': 2, 'mixed_tx': 4}

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--baseline-build', type=Path, required=True)
    ap.add_argument('--candidate-build', type=Path, required=True)
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--minimum-samples', type=int, default=100000)
    ap.add_argument('--stop-mode', choices=['fixed', 'keep-callers'], default='keep-callers')
    ap.add_argument('--threads', default='1,4')
    ap.add_argument('--payloads', default='64,4096')
    ap.add_argument('--works', default='changing_write,mixed50,mixed_tx')
    ap.add_argument('--keys', type=int, default=1024)
    ap.add_argument('--seed', type=int, default=490164)
    ap.add_argument('--cpus')
    ap.add_argument('--timeout', type=int, default=1800)
    ap.add_argument('--execute', action='store_true')
    args = ap.parse_args()
    if args.minimum_samples < 100000:
        raise ValueError('P99.9 qualification requires at least 100,000 samples per role per process')
    args.out = args.out.resolve()
    args.out.mkdir(parents=True, exist_ok=True)
    groups = [(work, threads) for work in args.works.split(',') for threads in map(int, args.threads.split(','))]
    random.Random(args.seed).shuffle(groups)
    plan = []
    for index, (work, threads) in enumerate(groups):
        needed = math.ceil(args.minimum_samples * DENOMINATOR[work] / threads)
        operations = ((needed + 3) // 4) * 4
        total = operations * threads
        populations = {'changing_write': {'write': total},
                       'mixed50': {'read': total // 2, 'write': total // 2},
                       'mixed_tx': {'read': total // 2, 'write': total // 4, 'transaction': total // 4}}[work]
        variants = 'baseline,candidate' if index % 2 == 0 else 'candidate,baseline'
        directory = args.out / f'{index:02d}-{work}-t{threads}'
        command = [sys.executable, str(HERE / 'run.py'), '--baseline-build', str(args.baseline_build.resolve()),
                   '--candidate-build', str(args.candidate_build.resolve()), '--out', str(directory),
                   '--variants', variants, '--works', work, '--threads', str(threads), '--payloads', args.payloads,
                   '--passes', 'latency', '--repetitions', '1', '--operations', str(operations),
                   '--stop-mode', args.stop_mode,
                   '--keys', str(args.keys), '--seed', str(args.seed + index), '--timeout', str(args.timeout)]
        if args.cpus:
            command += ['--cpus', args.cpus]
        plan.append({'group': index, 'work': work, 'threads': threads, 'payloads': args.payloads,
                     'operations_per_thread': operations, 'minimum_role_samples_per_process': populations,
                     'stop_mode': args.stop_mode,
                     'variants': variants, 'output': str(directory), 'argv': command})
    builds = {}
    for name, directory in [('baseline', args.baseline_build), ('candidate', args.candidate_build)]:
        receipt_bytes = (directory / 'build.json').read_bytes()
        receipt = json.loads(receipt_bytes)
        if hashlib.sha256(Path(receipt['binary']).read_bytes()).hexdigest() != receipt['binary_sha256']:
            raise ValueError(f'{name} executable differs from build receipt')
        builds[name] = {'build_receipt_sha256': hashlib.sha256(receipt_bytes).hexdigest(),
                        'binary_sha256': receipt['binary_sha256'], 'source_files': receipt['source_files']}
    manifest = {'purpose': 'one exploratory full-role P99.9 process per source and workload cell; no repeated-confirmation claim',
                'no_pooling_across_processes': True, 'minimum_samples': args.minimum_samples,
                'stop_mode': args.stop_mode, 'build_identities': builds,
                'population': 'minimum per-worker common prefix, then real requests until all workers reach quota; all successful requests counted' if args.stop_mode == 'keep-callers' else 'fixed work per worker',
                'generator_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                'runner_sha256': hashlib.sha256((HERE / 'run.py').read_bytes()).hexdigest(), 'groups': plan}
    plan_path = args.out / 'tail-plan.json'
    if plan_path.exists():
        if json.loads(plan_path.read_text()) != manifest:
            raise ValueError('existing preregistered tail plan differs; choose a new output directory')
    else:
        plan_path.write_text(json.dumps(manifest, indent=2))
    print(json.dumps(manifest, indent=2), flush=True)
    if not args.execute:
        return
    qualifications = []
    for group in plan:
        print(f'TAIL GROUP {group["group"]}: {group["work"]} threads={group["threads"]} '
              f'minimum operations/thread={group["operations_per_thread"]}; minimum per-role={group["minimum_role_samples_per_process"]}', flush=True)
        # run.py owns the complete paired-block lock; do not hold a second lock
        # here, which would deadlock a child using the same project lock.
        subprocess.run(group['argv'], check=True)
        directory = Path(group['output'])
        local = []
        for line in (directory / 'rows.jsonl').read_text().splitlines():
            row = json.loads(line)
            roles = {}
            for role in ACTIVE[group['work']]:
                entry = row['roles'][role]
                boundaries = {boundary: {'samples': entry[boundary]['samples'],
                                         'p999_ns': entry[boundary]['p999_ns'],
                                         'qualified': entry[boundary]['samples'] >= args.minimum_samples and entry[boundary]['p999_ns'] is not None}
                              for boundary in ['request', 'api']}
                roles[role] = boundaries
            qualified = all(x['qualified'] for role in roles.values() for x in role.values())
            record = {'id': row['id'], 'variant': row['variant'], 'work': row['work'], 'threads': row['threads'],
                      'payload': row['payload'], 'roles': roles, 'all_active_roles_qualified': qualified,
                      'actual_operations': row['operations'], 'stop': row.get('stop'),
                      'repetitions': 1, 'confirmation_replicated': False}
            local.append(record); qualifications.append(record)
            print(f'TAIL QUALIFICATION {row["id"]}: {json.dumps(record)}', flush=True)
        (directory / 'tail-qualification.json').write_text(json.dumps(local, indent=2))
        (args.out / 'tail-qualification.json').write_text(json.dumps(qualifications, indent=2))
        if not all(x['all_active_roles_qualified'] for x in local):
            raise RuntimeError('a process lacks its own qualified role population; no pooling or retry permitted')

if __name__ == '__main__':
    main()
