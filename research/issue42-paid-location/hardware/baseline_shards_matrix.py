#!/usr/bin/env python3
"""C3: append Baseline shard-count controls using the frozen C2 native ELF."""
import argparse
import json
from pathlib import Path
import random
import subprocess
import sys

import native_matrix

HERE = Path(__file__).resolve().parent
REPO = native_matrix.REPO
BINARY = native_matrix.BINARY
WRAPPER = native_matrix.WRAPPER
EXPECTED_ELF = 'be914efa3aec810ff274908a0534b8a6360e209082222fa1c57e0d9527f67857'
PLAN = HERE / 'C3_BASELINE_SHARDS_PLAN.md'
WORKLOADS = ['read', 'miss', 'ttl-read', 'renew', 'churn', 'tx2', 'sparse-expire']
digest = native_matrix.digest


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sources():
    return {**native_matrix.sources(), str(Path(__file__).relative_to(REPO)): digest(Path(__file__)),
            str(PLAN.relative_to(REPO)): digest(PLAN)}


def semantic_signature(data):
    state, result = data['data'], data['data']['result']
    return {**{key: state[key] for key in ('all_final_keys_verified', 'final_resident', 'final_sum', 'final_digest')},
            **{key: result[key] for key in ('operations', 'checksum', 'warmup_operations',
                                          'random_warmup_distinct_keys', 'sequential_measured_trace')}}


def c2_bindings():
    bindings, reference = [], {}
    current = native_matrix.sources()
    for latency, name in [(False, 'c2-native-throughput'), (True, 'c2-native-latency')]:
        directory = HERE / 'results' / name
        manifest = json.loads((directory / 'manifest.json').read_text())
        final = json.loads((directory / 'verification.json').read_text())
        require(manifest['latency_pass'] is latency, 'C2 phase mismatch')
        require(manifest['binary_sha256'] == EXPECTED_ELF, 'C2 ELF mismatch')
        require(manifest['sources'] == current, 'native source no longer matches frozen C2 ELF')
        require(final['sources_unchanged'] and final['binary_unchanged'], 'C2 binding failed')
        require(final['run_sha256'] == digest(directory / 'runs.jsonl'), 'C2 raw digest changed')
        rows = [json.loads(line) for line in (directory / 'runs.jsonl').read_text().splitlines()]
        require(len(rows) == final['rows'] == (147 if latency else 294), 'incomplete C2 matrix')
        for row in rows:
            if row['kind'] != 'baseline':
                continue
            data = row['observation']
            require(row['exit_code'] == 0 and row['timed_out'] is False
                    and data['shards'] == 16 and data['data']['all_final_keys_verified'], 'invalid C2 baseline reference')
            key = (latency, row['workload'], row['keys'])
            signature = semantic_signature(data)
            require(reference.setdefault(key, signature) == signature, 'C2 reference repeats disagree')
        bindings.append({'directory': str(directory.relative_to(REPO)), 'head': manifest['head'],
                         'manifest_sha256': digest(directory / 'manifest.json'),
                         'verification_sha256': digest(directory / 'verification.json'),
                         'runs_sha256': final['run_sha256'], 'binary_sha256': manifest['binary_sha256']})
    return bindings, reference


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--scratch', type=Path, required=True)
    parser.add_argument('--latency', action='store_true')
    parser.add_argument('--cpus', default='0')
    parser.add_argument('--repetitions', type=int, default=3)
    args = parser.parse_args()
    require(args.repetitions == 3, 'C3 declares three complete repeats')
    before = sources()
    dirty = subprocess.check_output(['git', 'status', '--porcelain', '--', *before], cwd=REPO, text=True)
    require(not dirty.strip(), 'all bound source and plan must be committed:\n' + dirty)
    bindings, reference = c2_bindings()
    require(digest(BINARY) == EXPECTED_ELF, 'actual ELF must be the frozen C2 native binary')
    require(not args.output.exists() or not any(args.output.iterdir()), 'output must be new')
    args.output.mkdir(parents=True, exist_ok=True)
    args.scratch.mkdir(parents=True, exist_ok=True)
    operations, sweep_operations = (100_000, 100_000) if args.latency else (1_000_000, 5_000)
    cases = []
    for rep in range(3):
        group = [dict(rep=rep, kind='baseline', shards=shards, workload=work, keys=n)
                 for n in ([65536] if args.latency else [4096, 65536])
                 for shards in [64, 256, 1024] for work in WORKLOADS]
        random.Random(4320261130 + rep).shuffle(group)
        cases.extend(group)
    manifest = {'head': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=REPO, text=True).strip(),
                'sources': before, 'binary_sha256': EXPECTED_ELF, 'runner_sha256': digest(Path(__file__)),
                'c2_campaigns': bindings, 'reused_existing_binary': True, 'build_executed': False,
                'argv': sys.argv, 'order': cases, 'latency_pass': args.latency,
                'measurement_operations': operations, 'sweep_operations': sweep_operations,
                'classification': 'exploratory; #35 physical admission blocked; appended same-ELF shard control, not a contemporaneous C2 randomized comparison'}
    (args.output / 'manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
    with (args.output / 'runs.jsonl').open('w') as output:
        for order, case in enumerate(cases):
            receipt = args.scratch / f'run-{order:04}.json'
            count = sweep_operations if case['workload'] == 'sparse-expire' else operations
            command = [sys.executable, str(WRAPPER), '--cpus', args.cpus, '--output', str(receipt),
                       '--repo', str(REPO), '--', str(BINARY), case['kind'], case['workload'],
                       str(case['keys']), str(count), '1' if args.latency else '0', str(case['shards'])]
            run = subprocess.run(command, cwd=REPO, text=True, capture_output=True)
            try:
                raw = json.loads(receipt.read_text())
            except (OSError, json.JSONDecodeError) as error:
                raw = {'receipt_error': str(error), 'stderr': run.stderr, 'exit_code': run.returncode}
            try:
                data = json.loads(raw.get('stdout', ''))
            except json.JSONDecodeError:
                data = None
            row = {'order': order, **case, 'observation': data, 'launcher_returncode': run.returncode,
                   **{key: raw.get(key) for key in ['exit_code', 'timed_out', 'binary_sha256_before',
                       'binary_sha256_after', 'initial_observed_affinity', 'resource_samples',
                       'whole_process_user_cpu_seconds', 'whole_process_system_cpu_seconds',
                       'whole_process_wall_seconds', 'minor_faults', 'major_faults',
                       'voluntary_context_switches', 'involuntary_context_switches', 'wait4_maxrss_kib']}}
            if raw.get('stderr'):
                row['stderr'] = raw['stderr']
            if raw.get('receipt_error'):
                row['receipt_error'] = raw['receipt_error']
            try:
                require(run.returncode == 0 and raw['exit_code'] == 0 and raw['timed_out'] is False, 'process failed')
                require(raw['binary_sha256_before'] == raw['binary_sha256_after'] == EXPECTED_ELF, 'ELF changed')
                require(data is not None and all(data[key] == case[key] for key in ('kind', 'workload', 'keys', 'shards')),
                        'returned configuration mismatch')
                require(data['schema_version'] == 1 and data['latency_pass'] is args.latency
                        and data['requested_operations'] == count, 'returned mode/count mismatch')
                require(semantic_signature(data) == reference[args.latency, case['workload'], case['keys']],
                        'C2 fixed trace/final-state reference mismatch')
                require(data['data']['hint'] == {}, 'unexpected prepared-query case')
                quantiles = data['data']['result']['latency']
                if args.latency:
                    require(quantiles['samples'] == count == 100_000, 'tail sample count')
                    values = [quantiles[key] for key in ('p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns')]
                    require(all(type(value) is int and value >= 0 for value in values)
                            and values == sorted(values), 'tail quantile ordering')
                else:
                    require(quantiles is None, 'throughput includes per-operation samples')
            except (ValueError, KeyError, TypeError) as error:
                row['validation_error'] = str(error)
            output.write(json.dumps(row, separators=(',', ':')) + '\n')
            output.flush()
            if 'validation_error' in row:
                raise SystemExit('failed row retained: ' + row['validation_error'])
            print(json.dumps({'order': order, **case, 'ns': data['data']['result']['ns_per_operation']}), flush=True)
    final = {'sources_unchanged': before == sources(), 'binary_unchanged': digest(BINARY) == EXPECTED_ELF,
             'rows': len(cases), 'run_sha256': digest(args.output / 'runs.jsonl')}
    (args.output / 'verification.json').write_text(json.dumps(final, indent=2) + '\n')
    require(final['sources_unchanged'] and final['binary_unchanged'], 'binding changed')


if __name__ == '__main__':
    main()
