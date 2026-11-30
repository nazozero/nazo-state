#!/usr/bin/env python3
"""Finite screen using the unchanged PR63 closed-loop acceptance harness."""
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

def sha(p):
    return hashlib.sha256(Path(p).read_bytes()).hexdigest()

def main():
    p = argparse.ArgumentParser()
    p.add_argument('--baseline', type=Path, required=True)
    p.add_argument('--candidate', type=Path, required=True)
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--baseline-source', type=Path, required=True)
    p.add_argument('--candidate-source', type=Path, required=True)
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=False)
    cpus = ','.join(map(str, sorted(os.sched_getaffinity(0))[:4]))
    binaries = {'baseline': a.baseline.resolve(), 'candidate': a.candidate.resolve(), 'kevy': a.baseline.resolve()}
    paths = ['src/commit.rs', 'src/journal.rs', 'src/durable.rs', 'src/store.rs', 'src/lib.rs', 'Cargo.toml', 'Cargo.lock']
    identity = {'elf': {k: sha(v) for k, v in binaries.items()}, 'sources': {
        name: {f: sha(root / f) for f in paths} for name, root in [('baseline', a.baseline_source), ('candidate', a.candidate_source)]},
        'runner_sha256': sha(__file__), 'cpus': cpus, 'rust': subprocess.check_output(['/home/agent/.cargo/bin/rustc', '-Vv'], text=True),
        'purpose': 'three-repetition screening; not final acceptance; no qualified P99.9 with small samples'}
    (a.out / 'identity.json').write_text(json.dumps(identity, indent=2))
    plan = [(rep, threads, payload, pass_, engine) for rep in range(3) for threads, payload in [(1, 64), (4, 4096)]
            for pass_ in ['throughput', 'latency'] for engine in ['baseline', 'candidate', 'kevy']]
    random.Random(0x496400).shuffle(plan)
    (a.out / 'plan.json').write_text(json.dumps(plan, indent=2))
    rows = []
    for pos, (rep, threads, payload, pass_, engine) in enumerate(plan):
        ident = f'{pos:03d}-r{rep}-t{threads}-v{payload}-{pass_}-{engine}'
        folder = a.out / ident
        folder.mkdir()
        command = ['taskset', '-c', cpus, str(binaries[engine]), '--engine', 'kevy' if engine == 'kevy' else 'nazo',
                   '--workload', 'changing_write', '--mode', 'durable', '--pass', pass_, '--threads', str(threads),
                   '--shards', '256', '--keys', '1024', '--payload', str(payload), '--seconds', '3', '--warmup', '0.25',
                   '--seed', str(0x42F10000 + rep), '--directory', str(folder / 'data')]
        receipt = {'id': ident, 'argv': command, 'engine': engine, 'rep': rep, 'threads': threads, 'payload': payload, 'pass': pass_}
        with open('/tmp/nazo-state-round5-timing.lock', 'a') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            assert sha(binaries[engine]) == identity['elf'][engine]
            receipt['start_ns'] = time.time_ns()
            result = subprocess.run(command, capture_output=True, text=True, timeout=180)
            receipt['end_ns'] = time.time_ns()
            receipt['returncode'] = result.returncode
            (folder / 'stdout.json').write_text(result.stdout)
            (folder / 'stderr.txt').write_text(result.stderr)
            receipt['stdout_sha256'] = sha(folder / 'stdout.json')
            (folder / 'receipt.json').write_text(json.dumps(receipt, indent=2))
        if result.returncode:
            raise RuntimeError(f'{ident} failed, retained without retry')
        value = json.loads(result.stdout)['result']
        assert value['oracle']['passed'] and value['clean_reopen_oracle']['passed']
        m = value['measurement']
        row = {k: receipt[k] for k in ['id', 'engine', 'rep', 'threads', 'payload', 'pass']}
        row.update(operations=m['operations'], ops_s=m['operations_per_second'], cpu_ns_op=m['total_cpu_ns_per_operation'],
                   rss_kib=m['total_sampled_peak']['rss_kib'], pss_kib=m['total_sampled_peak']['pss_kib'], **m['latency'])
        rows.append(row)
        with (a.out / 'rows.jsonl').open('a') as f:
            f.write(json.dumps(row) + '\n')
        print(f'{pos + 1}/{len(plan)} {ident} {row["ops_s"]:.1f}/s cpu={row["cpu_ns_op"]:.0f}ns/op', flush=True)
    pairs = []
    for threads, payload in [(1, 64), (4, 4096)]:
        for pass_ in ['throughput', 'latency']:
            by = {(r['rep'], r['engine']): r for r in rows if (r['threads'], r['payload'], r['pass']) == (threads, payload, pass_)}
            for num, den in [('candidate', 'baseline'), ('candidate', 'kevy'), ('baseline', 'kevy')]:
                for metric in ['ops_s', 'cpu_ns_op', 'rss_kib', 'pss_kib', 'p95_ns', 'p99_ns', 'p999_ns']:
                    if any(by[rep, e][metric] is None for rep in range(3) for e in [num, den]):
                        continue
                    ratios = [by[rep, num][metric] / by[rep, den][metric] for rep in range(3)]
                    pairs.append(dict(threads=threads, payload=payload, pass_=pass_, numerator=num, denominator=den,
                                      metric=metric, ratios=ratios, median=statistics.median(ratios), min=min(ratios), max=max(ratios)))
    (a.out / 'pairs.json').write_text(json.dumps(pairs, indent=2))
    print(json.dumps({'completed': len(rows), 'pairs_file': str(a.out / 'pairs.json')}))

if __name__ == '__main__':
    main()
