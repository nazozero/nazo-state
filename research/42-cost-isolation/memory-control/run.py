#!/usr/bin/env python3
"""Run a finite preregistered sequence. Never run concurrently with other timings."""
import argparse
import hashlib
import json
import math
import os
import platform
import statistics
import subprocess
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent

def sha(path):
    return hashlib.file_digest(path.open('rb'), 'sha256').hexdigest()

def read_optional(path):
    try:
        return {'available': True, 'text': Path(path).read_text()}
    except OSError as exc:
        return {'available': False, 'error': str(exc)}

def environment():
    cpu = Path('/proc/cpuinfo').read_text()
    models = sorted({x.split(':', 1)[1].strip() for x in cpu.splitlines() if x.startswith('model name')})
    return {'time_ns': time.time_ns(), 'platform': platform.platform(), 'pid': os.getpid(),
            'affinity': sorted(os.sched_getaffinity(0)), 'cpu_models': models,
            'proc_stat': read_optional('/proc/stat'), 'cgroup_membership': read_optional('/proc/self/cgroup'),
            'cgroup_cpu_stat': read_optional('/sys/fs/cgroup/cpu.stat'),
            'cgroup_cpu_max': read_optional('/sys/fs/cgroup/cpu.max')}

def summarize(path, threads, expected_manifest, rounds, workloads):
    records = [json.loads(line) for line in path.read_text().splitlines()]
    meta = [r for r in records if r['type'] == 'metadata']
    complete = [r for r in records if r['type'] == 'complete']
    if len(meta) != 1 or meta[0]['schema'] != 2 or meta[0]['source_manifest'] != expected_manifest:
        raise RuntimeError('ELF source manifest does not match fixed input manifest')
    if len(complete) != 1 or not complete[0]['ok']:
        raise RuntimeError('process did not report a complete run')
    rows = [r for r in records if r['type'] == 'phase' and r['measured']]
    if len(rows) != rounds * len(workloads) * 12 or not all(r['oracle_ok'] for r in rows):
        raise RuntimeError('missing phase or failed oracle')
    out = []
    for block in range(rounds):
        for work in workloads:
            for pair, other in [('A_vs_B', 'B'), ('A_vs_C', 'C'), ('A_vs_D', 'D')]:
                group = sorted((r for r in rows if r['block'] == block and r['workload'] == work and r['pair'] == pair), key=lambda r: r['slot'])
                expected = ['A', other, other, 'A'] if block % 2 == 0 else [other, 'A', 'A', other]
                if [r['engine'] for r in group] != expected or [r['slot'] for r in group] != list(range(4)):
                    raise RuntimeError('phase identity or ABBA/BAAB order mismatch')
                def ratio(field):
                    base = [r[field] for r in group if r['engine'] == 'A']
                    test = [r[field] for r in group if r['engine'] == other]
                    return math.exp(statistics.mean(map(math.log, test)) - statistics.mean(map(math.log, base)))
                out.append({'threads': threads, 'workload': work, 'block': block, 'pair': pair,
                    'throughput_ratio': ratio('throughput_ops_s'), 'cpu_per_op_ratio': ratio('cpu_ns_per_op'),
                    'minimum_phase_cpu_ns': min(r['process_cpu_ns'] for r in group),
                    'minimum_phase_wall_ns': min(r['wall_ns'] for r in group),
                    'phase_ids': [r['phase_id'] for r in group], 'pid': meta[0]['pid'],
                    'route_fingerprint_fnv64': meta[0]['route_fingerprint_fnv64'],
                    'bucket_fingerprint_fnv64': meta[0]['bucket_fingerprint_fnv64']})
    return out

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--binary', type=Path, default=HERE/'target/release/memory-control')
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--threads', default='1,4')
    p.add_argument('--ops', type=int, default=262144)
    p.add_argument('--warmup', type=int, default=4096)
    p.add_argument('--rounds', type=int, default=3)
    p.add_argument('--keys', type=int, default=16384)
    p.add_argument('--shards', type=int, default=256)
    p.add_argument('--seed', type=int, default=42)
    p.add_argument('--workloads', default='read,changing_write,mixed50,tx2')
    p.add_argument('--cpus', help='Optional taskset -c mask; this is not proof of exclusive hardware')
    p.add_argument('--timeout', type=int, default=600)
    p.add_argument('--plan-only', action='store_true')
    args = p.parse_args()
    args.binary = args.binary.resolve()
    if args.out.exists() and any(args.out.iterdir()):
        raise SystemExit('Refusing nonempty output directory: do not mix revisions or overwrite prior results')
    args.out.mkdir(parents=True, exist_ok=True)
    manifest = json.loads((HERE/'source-manifest.json').read_text())
    for name in ('baseline', 'p2', 'reader'):
        if sha(HERE/'sources'/f'{name}.rs') != manifest['sources'][name]['sha256']:
            raise SystemExit('Frozen source copy does not match manifest')
    file_inputs = ['Cargo.toml', 'Cargo.lock', 'src/main.rs', 'source-manifest.json', 'run.py', 'prepare.py']
    inputs = {name: sha(HERE/name) for name in file_inputs}
    workloads = args.workloads.split(',')
    commands = []
    for threads in map(int, args.threads.split(',')):
        command = [str(args.binary), '--threads', str(threads), '--ops', str(args.ops), '--warmup', str(args.warmup),
                   '--rounds', str(args.rounds), '--keys', str(args.keys), '--shards', str(args.shards),
                   '--seed', str(args.seed), '--workloads', args.workloads]
        if args.cpus:
            command = ['taskset', '-c', args.cpus] + command
        commands.append({'threads': threads, 'argv': command})
    plan = {'schema': 2, 'binary_sha256': sha(args.binary), 'inputs_sha256': inputs, 'source_manifest': manifest,
            'commands': commands, 'order': 'each invocation: alternating ABBA/BAAB blocks, rotating A/B, A/C, A/D pair order',
            'decision_rule': 'descriptive mechanism diagnostic; preserve all phases; no adoption/no-regression inference',
            'fixed_scope': vars(args) | {'binary': str(args.binary), 'out': str(args.out)},
            'environment_before': environment()}
    (args.out/'plan.json').write_text(json.dumps(plan, indent=2)+'\n')
    if args.plan_only:
        print(json.dumps({'plan_only': True, 'path': str(args.out/'plan.json')}))
        return
    all_rows = []
    for item in commands:
        name = f"threads-{item['threads']}"
        before = environment()
        with (args.out/f'{name}.jsonl').open('w') as stdout, (args.out/f'{name}.stderr').open('w') as stderr:
            result = subprocess.run(item['argv'], stdout=stdout, stderr=stderr, timeout=args.timeout)
        (args.out/f'{name}-environment.json').write_text(json.dumps({'before': before, 'after': environment(), 'returncode': result.returncode}, indent=2)+'\n')
        if result.returncode:
            raise SystemExit(f"{name} failed; retain its partial evidence; do not retry automatically")
        all_rows += summarize(args.out/f'{name}.jsonl', item['threads'], manifest, args.rounds, workloads)
    (args.out/'summary.json').write_text(json.dumps({'schema':2, 'binary_sha256':plan['binary_sha256'], 'blocks':all_rows,
        'scope':'Inline64 ordinary Store only. Same hash identity is within each PID. No raw latency sampling, RSS ranking, durability ranking, or adoption claim.'}, indent=2)+'\n')
    lines = ['# Fixed same-PID memory control', '', 'All ratios use the geometric mean of the two test phases divided by the two A phases in the same four-slot block.', '',
             '| Callers | Workload | Block | Pair | Throughput ratio | CPU/op ratio | Minimum CPU window (ms) |',
             '|---:|---|---:|---|---:|---:|---:|']
    for row in all_rows:
        lines.append(f"| {row['threads']} | {row['workload']} | {row['block']} | {row['pair']} | {row['throughput_ratio']:.6f} | {row['cpu_per_op_ratio']:.6f} | {row['minimum_phase_cpu_ns']/1e6:.3f} |")
    lines += ['', 'A and C are complete duplicate definitions of baseline source. B is complete P2 source. D is the reader-reservation prototype using ordinary Exclusive access. All four live stores share a cloned RandomState and identical verified shard/bucket/capacity layouts. Compiler code folding may merge identical A/C instructions.', '',
              'All fixed observations are retained. A/C is a mechanism control, not a numerical correction applied to A/B. No statistical zero-regression claim or production acceptance follows from this diagnostic.']
    (args.out/'SUMMARY.md').write_text('\n'.join(lines)+'\n')
    print(json.dumps({'completed':True, 'blocks':len(all_rows), 'output':str(args.out)}))

if __name__ == '__main__':
    main()
