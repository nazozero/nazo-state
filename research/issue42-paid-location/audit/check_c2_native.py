#!/usr/bin/env python3
"""Independent C2 native receipt/source/arithmetic audit; never runs a store.

The oracle is separate Python integer code, not an import of either runner or
Rust harness. Every repeat is retained. Quantile ordering/sample admission can
be audited from aggregates; individual latency samples were not archived.
"""
import argparse
from collections import Counter, defaultdict
import csv
from functools import lru_cache
import hashlib
import json
import math
from pathlib import Path
import random
import re
import statistics
import subprocess

MASK = (1 << 64) - 1
KINDS = ('baseline', 'box-direct', 'arena-direct', 'direct-native',
         'grouped-16', 'grouped-64', 'grouped-256')
WORKLOADS = ('read', 'miss', 'ttl-read', 'renew', 'churn', 'tx2', 'sparse-expire')
PREFIX = 'research/issue42-paid-location'
REPO = Path(__file__).resolve().parents[3]


def require(condition, context):
    if not condition:
        raise ValueError(context)


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def read_json(path):
    return json.loads(path.read_text())


def uint(value, context):
    require(type(value) is int and value >= 0, context)


def finite(value, context):
    require(type(value) in (int, float) and math.isfinite(value) and value >= 0, context)


def close(actual, expected, context):
    finite(actual, context)
    require(math.isclose(actual, expected, rel_tol=1e-12, abs_tol=1e-9),
            f'{context}: {actual!r} != {expected!r}')


def value_digest(values):
    result = 0xcbf29ce484222325
    for value in values:
        result = ((result ^ value) * 0x100000001b3) & MASK
    return result


@lru_cache(maxsize=None)
def replay(keys, count, warmup):
    """Exact public-action trace, including warmup; full state for tx2."""
    state = 0x4d595df4d0f33173
    values = list(range(1, keys + 1))
    initial_digest = value_digest(values)
    seen = set()
    read_checksum = tx_checksum = 0
    for step in range(warmup + count):
        state = (state ^ (state << 13)) & MASK
        state ^= state >> 7
        state = (state ^ (state << 17)) & MASK
        a = state % keys
        b = (a + 1) % keys
        old_a, old_b = values[a], values[b]
        values[a] = (old_a + 1) & MASK
        values[b] = (old_b - 1) & MASK
        if step < warmup:
            seen.add(a)
        else:
            read_checksum = (read_checksum + a + 1) & MASK
            tx_checksum = (tx_checksum + old_a + old_b) & MASK
    require(sum(values) & MASK == keys * (keys + 1) // 2, 'oracle tx2 sum')
    return {'read_checksum': read_checksum, 'tx_checksum': tx_checksum,
            'initial_digest': initial_digest, 'tx_digest': value_digest(values),
            'warmup_distinct': len(seen)}


@lru_cache(maxsize=None)
def committed_digest(repo, head, relative):
    content = subprocess.check_output(['git', 'show', f'{head}:{relative}'], cwd=repo)
    return hashlib.sha256(content).hexdigest()


def source_bindings(repo, manifest):
    """Enumerate committed source coverage independently of native_matrix.py."""
    head = manifest['head']
    require(re.fullmatch(r'[0-9a-f]{40}', head) is not None, 'commit identifier')
    roots = [f'{PREFIX}/hardware/native', 'research/round5-integrated/prototype',
             'research/round5-integrated/arena', f'{PREFIX}/direct-native',
             f'{PREFIX}/grouped-swiss', 'src']
    tracked = subprocess.check_output(
        ['git', 'ls-tree', '-r', '--name-only', head, '--', *roots], cwd=repo, text=True)
    expected = {name for name in tracked.splitlines()
                if Path(name).suffix in {'.rs', '.toml', '.lock'}
                and 'target' not in Path(name).parts}
    expected.update({'Cargo.toml', 'Cargo.lock', 'benchmarks/src/resources.rs',
                     'research/round5-integrated/hardware/run_observed.py',
                     f'{PREFIX}/hardware/native_matrix.py',
                     f'{PREFIX}/hardware/C2_NATIVE_PLAN.md'})
    require(set(manifest['sources']) == expected, 'complete transitive source set')
    for relative, wanted in manifest['sources'].items():
        require(committed_digest(repo, head, relative) == wanted, f'Git source: {relative}')
        require(digest(repo / relative) == wanted, f'current source: {relative}')
    runner = f'{PREFIX}/hardware/native_matrix.py'
    require(manifest['runner_sha256'] == manifest['sources'][runner], 'runner binding')
    build = manifest['build_command']
    require('+1.100.0' in build and all(x in build for x in ('--release', '--offline', '--locked')),
            'exact release/offline/locked build command')
    require(Path(build[build.index('--manifest-path') + 1]).resolve()
            == repo / PREFIX / 'hardware/native/Cargo.toml', 'compiled crate path')
    return len(expected)


def parse_cpus(text):
    cpus = set()
    for part in text.split(','):
        bounds = part.split('-')
        low = int(bounds[0])
        high = int(bounds[-1])
        cpus.update(range(low, high + 1))
    return cpus


def metrics(row):
    result = row['observation']['data']['result']
    values = {name: result[name] for name in
              ('elapsed_ns', 'ns_per_operation', 'operations_per_second',
               'process_cpu_ns', 'cpu_ns_per_operation')}
    cpu = result['process_cpu_ns']
    values['mean_process_cpu_cores'] = None if cpu is None else cpu / result['elapsed_ns']
    for endpoint in ('before', 'after'):
        for name in ('rss_kib', 'pss_kib', 'lifetime_rss_peak_kib'):
            values[f'{endpoint}_{name}'] = result[endpoint][name]
    for name in ('whole_process_user_cpu_seconds', 'whole_process_system_cpu_seconds',
                 'whole_process_wall_seconds', 'wait4_maxrss_kib', 'minor_faults',
                 'major_faults', 'voluntary_context_switches', 'involuntary_context_switches'):
        values[name] = row[name]
    if result['latency'] is not None:
        for name in ('p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns'):
            values[name] = result['latency'][name]
    return values


def summarize(rows, latency):
    groups = defaultdict(list)
    for row in rows:
        groups[(row['kind'], row['workload'], row['keys'])].append(row)
    summary = []
    for (kind, work, keys), group in sorted(groups.items()):
        require(sorted(row['rep'] for row in group) == [0, 1, 2], 'three repeats per group')
        repeats = [{'rep': row['rep'], 'order': row['order'], 'metrics': metrics(row)}
                   for row in sorted(group, key=lambda x: x['rep'])]
        fields = sorted({name for repeat in repeats for name in repeat['metrics']})
        stats = {}
        for name in fields:
            values = [item['metrics'][name] for item in repeats if item['metrics'][name] is not None]
            stats[name] = {'observed_repetitions': len(values),
                           'min': min(values) if values else None,
                           'median': statistics.median(values) if values else None,
                           'max': max(values) if values else None}
        result = group[0]['observation']['data']['result']
        summary.append({'phase': 'latency' if latency else 'throughput', 'kind': kind,
                        'workload': work, 'keys': keys, 'repetitions': 3,
                        'operations_per_repeat': result['operations'],
                        'warmup_operations': result['warmup_operations'],
                        'unit': 'complete cycle' if work in {'churn', 'sparse-expire'} else
                                'two-key transaction' if work == 'tx2' else 'public operation',
                        'metrics': stats, 'repeats': repeats})
    baseline = {(x['workload'], x['keys']): x for x in summary if x['kind'] == 'baseline'}
    for item in summary:
        reference = baseline[item['workload'], item['keys']]['metrics']
        item['median_ratio_to_baseline'] = {
            name: stat['median'] / reference[name]['median']
            for name, stat in item['metrics'].items()
            if stat['median'] is not None and reference[name]['median'] not in (None, 0)}
    return summary


def verify(repo, directory):
    manifest = read_json(directory / 'manifest.json')
    completion = read_json(directory / 'verification.json')
    rows = [json.loads(line) for line in (directory / 'runs.jsonl').read_text().splitlines()]
    latency = manifest['latency_pass']
    require(type(latency) is bool, 'phase flag')
    require(manifest['measurement_operations'] == (100_000 if latency else 1_000_000), 'declared ops')
    require(manifest['sweep_operations'] == (100_000 if latency else 5_000), 'declared cycle count')
    expected_count = 147 if latency else 294
    require(len(rows) == completion['rows'] == len(manifest['order']) == expected_count, 'complete rows')
    require(completion['sources_unchanged'] is True and completion['binary_unchanged'] is True,
            'runner source/ELF completion')
    require(completion['run_sha256'] == digest(directory / 'runs.jsonl'), 'raw result digest')
    bindings = source_bindings(repo, manifest)
    binary = repo / PREFIX / 'hardware/native/target/release/paid-native-controls'
    require(digest(binary) == manifest['binary_sha256'], 'actual linked ELF digest')
    with binary.open('rb') as stream:
        require(stream.read(4) == b'\x7fELF', 'ELF magic')
    expected_cases = []
    for rep in range(3):
        cases = [dict(rep=rep, kind=kind, workload=work, keys=n)
                 for n in ([65536] if latency else [4096, 65536])
                 for kind in KINDS for work in WORKLOADS]
        random.Random(4220261130 + rep).shuffle(cases)
        expected_cases.extend(cases)
    require(manifest['order'] == expected_cases, 'complete declared shuffled configuration order')
    argv = manifest['argv']
    cpus = parse_cpus(argv[argv.index('--cpus') + 1] if '--cpus' in argv else '0')
    counts = Counter(rows=len(rows), git_source_bindings=bindings, current_source_bindings=bindings)
    for index, (row, case) in enumerate(zip(rows, expected_cases)):
        at = f'{directory.name} row {index} {case}'
        require(row['order'] == index and all(row[k] == v for k, v in case.items()), at + ' case')
        require(row['exit_code'] == 0 and row['timed_out'] is False and 'error' not in row, at + ' exit')
        require(row['binary_sha256_before'] == row['binary_sha256_after'] == manifest['binary_sha256'], at + ' ELF')
        require(parse_cpus(row['initial_observed_affinity']) == cpus, at + ' affinity')
        observation = row['observation']
        for key in ('kind', 'workload', 'keys'):
            require(observation[key] == case[key], at + ' returned ' + key)
        require(observation['schema_version'] == 1 and observation['shards'] == 16
                and observation['latency_pass'] is latency, at + ' returned mode')
        n, work = case['keys'], case['workload']
        operations = manifest['sweep_operations' if work == 'sparse-expire' else 'measurement_operations']
        warmup = 100 if work == 'sparse-expire' else 10_000
        state = observation['data']
        result = state['result']
        require(observation['requested_operations'] == result['operations'] == operations, at + ' operations')
        expected = replay(n, operations, warmup)
        checksum = (expected['tx_checksum'] if work == 'tx2' else
                    0 if work == 'miss' else operations if work in {'renew', 'sparse-expire'}
                    else expected['read_checksum'])
        expected_digest = expected['tx_digest' if work == 'tx2' else 'initial_digest']
        require(result['checksum'] == checksum, at + ' independently replayed checksum')
        require(result['warmup_operations'] == warmup
                and result['random_warmup_distinct_keys'] == expected['warmup_distinct']
                and result['sequential_measured_trace'] is False, at + ' warmup/trace')
        require(state['all_final_keys_verified'] is True and state['final_resident'] == n
                and state['final_sum'] == n * (n + 1) // 2
                and state['final_digest'] == expected_digest and state['hint'] == {}, at + ' final state')
        counts['independent_checksum_checks'] += 1
        counts['independent_final_digest_checks'] += 1
        counts['warmup_trace_checks'] += 1
        elapsed = result['elapsed_ns']
        uint(elapsed, at + ' elapsed')
        require(elapsed > 0, at + ' positive elapsed')
        close(result['ns_per_operation'], elapsed / operations, at + ' ns/op')
        close(result['operations_per_second'], operations * 1e9 / elapsed, at + ' throughput')
        counts['arithmetic_checks'] += 2
        cpu = result['process_cpu_ns']
        if cpu is None:
            require(result['cpu_ns_per_operation'] is None, at + ' missing CPU')
            counts['missing_process_cpu_rows'] += 1
        else:
            uint(cpu, at + ' CPU ns')
            close(result['cpu_ns_per_operation'], cpu / operations, at + ' CPU ns/op')
            counts['arithmetic_checks'] += 1
        for endpoint in ('before', 'after'):
            for name, value in result[endpoint].items():
                if value is None:
                    counts['missing_' + endpoint + '_' + name] += 1
                elif name == 'cpu_seconds':
                    finite(value, at + ' procfs CPU')
                else:
                    uint(value, at + ' resource ' + name)
        for name in ('resource_samples', 'wait4_maxrss_kib', 'minor_faults', 'major_faults',
                     'voluntary_context_switches', 'involuntary_context_switches'):
            uint(row[name], at + ' ' + name)
        for name in ('whole_process_user_cpu_seconds', 'whole_process_system_cpu_seconds', 'whole_process_wall_seconds'):
            finite(row[name], at + ' ' + name)
        require(row['whole_process_wall_seconds'] >= elapsed / 1e9, at + ' whole process contains phase')
        q = result['latency']
        if latency:
            require(q['samples'] == operations and operations >= 100_000, at + ' tail sample count')
            names = ('p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns')
            values = [q[name] for name in names]
            for value in values:
                uint(value, at + ' quantile')
            require(values == sorted(values), at + ' quantile order')
            require(q['method'] == 'nearest rank; no timer subtraction; closed-loop operation latency', at + ' quantile method')
            counts['quantile_order_checks'] += 1
            counts['latency_samples'] += operations
        else:
            require(q is None, at + ' separate throughput pass')
    record = {'directory': str(directory.relative_to(repo)), 'head': manifest['head'],
              'manifest_sha256': digest(directory / 'manifest.json'),
              'verification_sha256': digest(directory / 'verification.json'),
              'runs_sha256': digest(directory / 'runs.jsonl'),
              'actual_binary_sha256': manifest['binary_sha256'],
              'source_manifest_sha256': hashlib.sha256(json.dumps(manifest['sources'], sort_keys=True).encode()).hexdigest(),
              'counts': dict(counts), 'all_checks_passed': True}
    return record, summarize(rows, latency), manifest


def verify_recorded_codegen(repo, binary, binary_hash):
    path = repo / PREFIX / 'hardware/codegen-c2-native.json'
    receipt = read_json(path)
    require(receipt['actual_elf_sha256'] == binary_hash, 'codegen ELF binding')
    require(receipt['source_sha256'] == digest(repo / PREFIX / 'hardware/native/src/main.rs'), 'codegen source binding')
    assembly = subprocess.check_output(['objdump', '-d', '-C', str(binary)], text=True)
    findings = []
    for item in receipt['wrappers']:
        start = assembly.index(item['header'])
        end = assembly.find('\n\n', start)
        actual = assembly[start:end].strip()
        require(actual == item['disassembly'].strip(), 'recorded wrapper disassembly ' + item['label'])
        require('lock cmpxchg' in actual and 'lock xadd' in actual, 'read guard instructions')
        findings.append({'label': item['label'], 'header': item['header'],
                         'disassembly_matches': True, 'guard_instructions_present': True})
    return {'receipt_sha256': digest(path), 'wrappers': findings,
            'scope': 'Freshly disassembled archived wrappers; static code, not retired instructions.'}


def write_summary(output, groups, audit):
    output.mkdir(parents=True, exist_ok=True)
    js = output / 'c2-native-independent-summary.json'
    cs = output / 'c2-native-independent-summary.csv'
    md = output / 'C2_NATIVE_NUMERICAL_REVIEW.md'
    js.write_text(json.dumps({'groups': groups,
        'scope': 'All three repeats plus min/median/max for every configuration; no pooled percentiles.'}, indent=2) + '\n')
    fields = sorted({name for item in groups for name in item['metrics']})
    identity = ['phase', 'kind', 'workload', 'keys', 'repetitions', 'operations_per_repeat', 'warmup_operations', 'unit']
    with cs.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=identity +
            [name + '_' + stat for name in fields for stat in ('min', 'median', 'max')])
        writer.writeheader()
        for item in groups:
            row = {name: item[name] for name in identity}
            row.update({name + '_' + stat: values[stat] for name, values in item['metrics'].items()
                        for stat in ('min', 'median', 'max')})
            writer.writerow(row)
    lines = ['# C2 native independent numerical review', '',
        'Reviewer: `/root/direct_native`, a non-author/non-operator of the native harness and matrix. '
        'I authored the direct-native engine; this is not an independent engine certification.', '',
        '**All archived run, source, actual-ELF, trace and aggregate arithmetic checks passed.** '
        'No benchmark was rerun by this audit. Complete configurations and all three repeats are retained.', '',
        'The source-bound harness checks exact final presence/value for every key. This audit independently '
        'reconstructs the integer trace, every transaction return checksum and expected final digest. '
        'The raw files retain aggregates, not individual operation durations: quantile order and sample counts '
        'are verified; individual nearest-rank quantiles cannot be reconstructed.', '',
        'Each table cell is **median [minimum, maximum]** of three runs. CPU is process CPU nanoseconds '
        'per operation; memory is a whole-process endpoint including harness state. Sparse expiry and churn '
        'are complete cycles; tx2 is a complete two-key transaction. Baseline renewal uses scalar-copy update. '
        'These are exploratory guest observations; #35 physical/PMU admission remains blocked. '
        'No pooled percentile, open-loop service latency, exclusive-host or hardware-counter claim is made.', '']
    for run in audit['runs']:
        lines += [f"- `{run['directory']}`: {run['counts']['rows']} rows; raw SHA-256 `{run['runs_sha256']}`."]
    lines += ['', f"Actual linked ELF SHA-256: `{audit['runs'][0]['actual_binary_sha256']}`.", '']
    index = {(x['phase'], x['keys'], x['workload'], x['kind']): x for x in groups}
    tables = [('throughput', n, field, title) for n in (4096, 65536)
              for field, title in [('ns_per_operation', 'elapsed ns per operation'),
                                   ('cpu_ns_per_operation', 'CPU ns per operation'),
                                   ('after_rss_kib', 'after-phase RSS KiB'),
                                   ('after_pss_kib', 'after-phase PSS KiB')]]
    tables += [('latency', 65536, field, title) for field, title in
               [('p95_ns', 'P95 ns'), ('p99_ns', 'P99 ns'), ('p999_ns', 'P99.9 ns')]]
    for phase, n, field, title in tables:
        lines += [f'## {phase}, {n:,} keys: {title}', '',
                  '| Workload | ' + ' | '.join(KINDS) + ' |',
                  '| --- | ' + ' | '.join(['---:'] * len(KINDS)) + ' |']
        for work in WORKLOADS:
            cells = []
            for kind in KINDS:
                values = index[phase, n, work, kind]['metrics'][field]
                if values['median'] is None:
                    cells.append('unavailable')
                else:
                    decimals = 3 if field in {'ns_per_operation', 'cpu_ns_per_operation'} else 0
                    cells.append(f"{values['median']:.{decimals}f} [{values['min']:.{decimals}f}, {values['max']:.{decimals}f}]")
            lines.append('| ' + work + ' | ' + ' | '.join(cells) + ' |')
        lines.append('')
    md.write_text('\n'.join(lines) + '\n')
    return {'groups': len(groups), 'metric_triplets': sum(len(x['metrics']) for x in groups),
            'json_sha256': digest(js), 'csv_sha256': digest(cs), 'review_sha256': digest(md)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', nargs='*', type=Path)
    parser.add_argument('--repo', type=Path, default=REPO)
    parser.add_argument('--output-dir', type=Path, default=Path(__file__).resolve().parent)
    args = parser.parse_args()
    repo = args.repo.resolve()
    directories = args.directory or [repo / PREFIX / 'hardware/results' / name
                                    for name in ('c2-native-throughput', 'c2-native-latency')]
    require(len(directories) == 2, 'both complete throughput and latency directories required')
    records, groups, manifests = [], [], []
    for directory in directories:
        record, summary, manifest = verify(repo, directory.resolve())
        records.append(record)
        groups.extend(summary)
        manifests.append(manifest)
    require({x['latency_pass'] for x in manifests} == {False, True}, 'exactly two distinct phases')
    require(manifests[0]['binary_sha256'] == manifests[1]['binary_sha256']
            and manifests[0]['sources'] == manifests[1]['sources'], 'same-source same-ELF two phases')
    binary = repo / PREFIX / 'hardware/native/target/release/paid-native-controls'
    audit = {'reviewer': 'direct_native; native harness/matrix non-author and non-operator; direct engine author',
             'script_sha256': digest(Path(__file__)), 'runs': records,
             'codegen': verify_recorded_codegen(repo, binary, manifests[0]['binary_sha256']),
             'independent_trace_configurations': replay.cache_info().currsize,
             'all_checks_passed': True, 'individual_latency_quantiles_reconstructed': False}
    audit['summary'] = write_summary(args.output_dir, groups, audit)
    path = args.output_dir / 'c2-native-independent-checks.json'
    path.write_text(json.dumps(audit, indent=2) + '\n')
    print(json.dumps({'checks': str(path), 'rows': sum(x['counts']['rows'] for x in records),
                      'groups': len(groups), 'all_checks_passed': True}, indent=2))


if __name__ == '__main__':
    main()
