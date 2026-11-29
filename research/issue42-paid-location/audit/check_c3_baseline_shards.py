#!/usr/bin/env python3
"""Independent C3 native audit; never imports a matrix or executes an engine.

Reuses only the existing non-author Python integer trace oracle. C3 source,
configuration, arithmetic, reference and aggregation gates are defined here.
Run only after the coordinating operator releases the numerical-audit window.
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
import statistics
import subprocess

from check_c2_native import replay

REPO = Path(__file__).resolve().parents[3]
PREFIX = 'research/issue42-paid-location'
HARDWARE = f'{PREFIX}/hardware'
RUNNER = f'{HARDWARE}/baseline_shards_matrix.py'
PLAN = f'{HARDWARE}/C3_BASELINE_SHARDS_PLAN.md'
ELF = 'be914efa3aec810ff274908a0534b8a6360e209082222fa1c57e0d9527f67857'
REVIEWED_RUNNER = '20dae965c5bb2dd66b61b0b0535f672d2e9743854f321fa266c976c922b2895e'
REVIEWED_PLAN = 'b687c3220b0f3395cadbe2f66c0c73b389bc4b235103c063c467c9356acabbf5'
WORKLOADS = ('read', 'miss', 'ttl-read', 'renew', 'churn', 'tx2', 'sparse-expire')
SHARDS = (64, 256, 1024)


def require(condition, context):
    if not condition:
        raise ValueError(context)


def digest(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def read_json(path):
    return json.loads(Path(path).read_text())


def uint(value, context):
    require(type(value) is int and value >= 0, context)


def finite(value, context):
    require(type(value) in (int, float) and math.isfinite(value) and value >= 0, context)


def close(actual, expected, context):
    finite(actual, context)
    require(math.isclose(actual, expected, rel_tol=1e-12, abs_tol=1e-9),
            f'{context}: {actual!r} != {expected!r}')


def cpu_set(text):
    result = set()
    for part in text.split(','):
        span = [int(n) for n in part.split('-')]
        result.update(range(span[0], span[-1]+1))
    return result


@lru_cache(maxsize=None)
def committed_hash(repo, head, path):
    contents = subprocess.check_output(['git', 'show', f'{head}:{path}'], cwd=repo)
    return hashlib.sha256(contents).hexdigest()


def source_gate(repo, manifest):
    head = manifest['head']
    require(len(head) == 40 and all(c in '0123456789abcdef' for c in head), 'commit identifier')
    roots = [f'{HARDWARE}/native', 'research/round5-integrated/prototype',
             'research/round5-integrated/arena', f'{PREFIX}/direct-native',
             f'{PREFIX}/grouped-swiss', 'src']
    listing = subprocess.check_output(['git', 'ls-tree', '-r', '--name-only', head, '--', *roots],
                                     cwd=repo, text=True)
    expected = {p for p in listing.splitlines() if Path(p).suffix in {'.rs', '.toml', '.lock'}
                and 'target' not in Path(p).parts}
    expected.update({'Cargo.toml', 'Cargo.lock', 'benchmarks/src/resources.rs',
                     'research/round5-integrated/hardware/run_observed.py',
                     f'{HARDWARE}/native_matrix.py', f'{HARDWARE}/C2_NATIVE_PLAN.md', RUNNER, PLAN})
    require(set(manifest['sources']) == expected, 'independently enumerated C3 source coverage')
    for path, sha in manifest['sources'].items():
        require(committed_hash(repo, head, path) == sha, 'committed source ' + path)
        require(digest(repo/path) == sha, 'current source ' + path)
    require(manifest['sources'][RUNNER] == manifest['runner_sha256'] == REVIEWED_RUNNER,
            'reviewed C3 runner bytes')
    require(manifest['sources'][PLAN] == REVIEWED_PLAN, 'reviewed C3 plan bytes')
    require(manifest['binary_sha256'] == ELF and manifest['reused_existing_binary'] is True
            and manifest['build_executed'] is False, 'frozen native ELF reuse without build')
    return len(expected)


def c2_references(repo, native_sources):
    """Bind existing evidence; do not rerun its benchmarks or full old audit."""
    evidence = read_json(repo/PREFIX/'audit/c2-native-independent-checks.json')
    oracle_path = Path(__file__).with_name('check_c2_native.py')
    require(evidence['all_checks_passed'] is True, 'completed independent C2 audit')
    require(evidence['script_sha256'] == digest(oracle_path), 'reused independent oracle identity')
    old_receipts = {r['directory']: r for r in evidence['runs']}
    bindings, controls = [], []
    for latency, name in [(False, 'c2-native-throughput'), (True, 'c2-native-latency')]:
        relative = f'{HARDWARE}/results/{name}'
        directory = repo/relative
        manifest = read_json(directory/'manifest.json')
        completion = read_json(directory/'verification.json')
        raw_hash = digest(directory/'runs.jsonl')
        require(manifest['latency_pass'] is latency and manifest['binary_sha256'] == ELF,
                'C2 reference mode/ELF')
        require(manifest['sources'] == native_sources, 'C2/C3 inherited source equality')
        require(completion['sources_unchanged'] is True and completion['binary_unchanged'] is True,
                'C2 completed bindings')
        require(completion['run_sha256'] == raw_hash == old_receipts[relative]['runs_sha256'],
                'C2 independently audited raw file')
        require(digest(directory/'manifest.json') == old_receipts[relative]['manifest_sha256']
                and digest(directory/'verification.json') == old_receipts[relative]['verification_sha256'],
                'C2 independently audited manifest/completion')
        build = manifest['build_command']
        require('+1.100.0' in build and all(s in build for s in ('--release', '--offline', '--locked')),
                'inherited exact Rust release build')
        rows = [json.loads(line) for line in (directory/'runs.jsonl').read_text().splitlines()]
        require(len(rows) == completion['rows'] == (147 if latency else 294), 'complete archived C2 matrix')
        for row in rows:
            if row['kind'] in {'baseline', 'grouped-64'}:
                require(row['observation']['shards'] == 16, 'C2 reference shard configuration')
                controls.append((latency, row))
        bindings.append({'directory': relative, 'head': manifest['head'],
                         'manifest_sha256': digest(directory/'manifest.json'),
                         'verification_sha256': digest(directory/'verification.json'),
                         'runs_sha256': raw_hash, 'binary_sha256': ELF})
    return bindings, controls, {'audit_sha256': digest(repo/PREFIX/'audit/c2-native-independent-checks.json'),
                                'oracle_sha256': digest(oracle_path)}


def metrics(row):
    result = row['observation']['data']['result']
    values = {name: result[name] for name in ['elapsed_ns', 'ns_per_operation',
        'operations_per_second', 'process_cpu_ns', 'cpu_ns_per_operation']}
    cpu = result['process_cpu_ns']
    values['mean_process_cpu_cores'] = None if cpu is None else cpu/result['elapsed_ns']
    for endpoint in ['before', 'after']:
        for name in ['rss_kib', 'pss_kib', 'lifetime_rss_peak_kib']:
            values[endpoint+'_'+name] = result[endpoint][name]
    for name in ['whole_process_user_cpu_seconds', 'whole_process_system_cpu_seconds',
                 'whole_process_wall_seconds', 'wait4_maxrss_kib', 'minor_faults', 'major_faults',
                 'voluntary_context_switches', 'involuntary_context_switches']:
        values[name] = row[name]
    if result['latency'] is not None:
        values.update({name: result['latency'][name]
                       for name in ['p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns']})
    return values


def summarize(rows, latency, campaign):
    groups = defaultdict(list)
    for row in rows:
        groups[(row['kind'], row['observation']['shards'], row['workload'], row['keys'])].append(row)
    answer = []
    for (kind, shards, work, keys), group in sorted(groups.items()):
        require(sorted(row['rep'] for row in group) == [0, 1, 2], 'exactly three distinct repetitions')
        repeats = [{'rep': row['rep'], 'order': row['order'], 'metrics': metrics(row)}
                   for row in sorted(group, key=lambda r: r['rep'])]
        summaries = {}
        for name in sorted(repeats[0]['metrics']):
            values = [r['metrics'][name] for r in repeats if r['metrics'][name] is not None]
            summaries[name] = {'observed_repetitions': len(values),
                               'min': min(values) if values else None,
                               'median': statistics.median(values) if values else None,
                               'max': max(values) if values else None}
        result = group[0]['observation']['data']['result']
        answer.append({'campaign': campaign, 'phase': 'latency' if latency else 'throughput',
                       'kind': kind, 'shards': shards, 'workload': work, 'keys': keys,
                       'operations_per_repeat': result['operations'],
                       'warmup_operations': result['warmup_operations'], 'repetitions': 3,
                       'unit': 'complete cycle' if work in {'churn', 'sparse-expire'} else
                               'two-key transaction' if work == 'tx2' else 'public operation',
                       'metrics': summaries, 'repeats': repeats})
    return answer


def verify_run(row, case, latency, cpus, counts, context):
    require(row['launcher_returncode'] == row['exit_code'] == 0 and row['timed_out'] is False,
            context+' process success')
    require('validation_error' not in row and 'receipt_error' not in row, context+' no rejected receipt')
    require(row['binary_sha256_before'] == row['binary_sha256_after'] == ELF, context+' actual ELF')
    require(cpu_set(row['initial_observed_affinity']) == cpus, context+' observed logical affinity')
    observed = row['observation']
    require(observed['schema_version'] == 1 and observed['latency_pass'] is latency, context+' mode')
    require(all(observed[k] == case[k] for k in ('kind', 'shards', 'workload', 'keys')),
            context+' exact returned configuration')
    n, work = case['keys'], case['workload']
    ops = 100_000 if latency else 5_000 if work == 'sparse-expire' else 1_000_000
    warmup = 100 if work == 'sparse-expire' else 10_000
    state, result = observed['data'], observed['data']['result']
    require(observed['requested_operations'] == result['operations'] == ops, context+' action count')
    expected = replay(n, ops, warmup)
    checksum = (expected['tx_checksum'] if work == 'tx2' else 0 if work == 'miss' else
                ops if work in {'renew', 'sparse-expire'} else expected['read_checksum'])
    require(result['checksum'] == checksum, context+' independently replayed checksum')
    require(result['warmup_operations'] == warmup
            and result['random_warmup_distinct_keys'] == expected['warmup_distinct']
            and result['sequential_measured_trace'] is False, context+' warmup and trace')
    require(state['all_final_keys_verified'] is True and state['final_resident'] == n
            and state['final_sum'] == n*(n+1)//2
            and state['final_digest'] == expected['tx_digest' if work == 'tx2' else 'initial_digest']
            and state['hint'] == {}, context+' independently replayed final state')
    counts['trace_checksum_checks'] += 1
    counts['final_digest_checks'] += 1
    counts['warmup_distinct_checks'] += 1
    elapsed = result['elapsed_ns']
    uint(elapsed, context+' elapsed nanoseconds')
    require(elapsed > 0, context+' positive elapsed')
    close(result['ns_per_operation'], elapsed/ops, context+' ns/action')
    close(result['operations_per_second'], ops*1e9/elapsed, context+' actions/second')
    counts['arithmetic_checks'] += 2
    if result['process_cpu_ns'] is None:
        require(result['cpu_ns_per_operation'] is None, context+' absent CPU normalization')
        counts['missing_process_cpu_rows'] += 1
    else:
        uint(result['process_cpu_ns'], context+' CPU nanoseconds')
        close(result['cpu_ns_per_operation'], result['process_cpu_ns']/ops, context+' CPU ns/action')
        counts['arithmetic_checks'] += 1
    for endpoint in ['before', 'after']:
        for name, value in result[endpoint].items():
            if value is None:
                counts['missing_'+endpoint+'_'+name] += 1
            elif name == 'cpu_seconds':
                finite(value, context+' procfs CPU')
            else:
                uint(value, context+' process resource '+name)
    for name in ['resource_samples', 'wait4_maxrss_kib', 'minor_faults', 'major_faults',
                 'voluntary_context_switches', 'involuntary_context_switches']:
        uint(row[name], context+' '+name)
    for name in ['whole_process_user_cpu_seconds', 'whole_process_system_cpu_seconds', 'whole_process_wall_seconds']:
        finite(row[name], context+' '+name)
    require(row['whole_process_wall_seconds'] >= elapsed/1e9, context+' whole process includes timed phase')
    q = result['latency']
    if latency:
        require(q['samples'] == ops == 100_000, context+' P99.9 sample admission')
        values = [q[k] for k in ['p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns']]
        for value in values:
            uint(value, context+' quantile')
        require(values == sorted(values) and values[-1] <= elapsed, context+' quantile order/phase bound')
        require(q['method'] == 'nearest rank; no timer subtraction; closed-loop operation latency',
                context+' quantile method')
        counts['quantile_order_checks'] += 1
        counts['reported_latency_samples'] += ops
    else:
        require(q is None, context+' no throughput latency vector')


def verify(repo, directory, prior_bindings):
    manifest = read_json(directory/'manifest.json')
    completion = read_json(directory/'verification.json')
    rows = [json.loads(line) for line in (directory/'runs.jsonl').read_text().splitlines()]
    latency = manifest['latency_pass']
    require(type(latency) is bool, 'phase flag')
    require(manifest['measurement_operations'] == (100_000 if latency else 1_000_000)
            and manifest['sweep_operations'] == (100_000 if latency else 5_000), 'fixed C3 operation counts')
    require(manifest['c2_campaigns'] == prior_bindings, 'exact independently bound C2 reference files')
    count = 63 if latency else 126
    require(len(rows) == completion['rows'] == len(manifest['order']) == count, 'complete C3 matrix')
    require(completion['sources_unchanged'] is True and completion['binary_unchanged'] is True,
            'successful C3 source/ELF completion')
    require(completion['run_sha256'] == digest(directory/'runs.jsonl'), 'C3 raw result digest')
    source_count = source_gate(repo, manifest)
    expected_order = []
    for rep in range(3):
        cases = [dict(rep=rep, kind='baseline', shards=s, workload=w, keys=n)
                 for n in ([65536] if latency else [4096, 65536]) for s in SHARDS for w in WORKLOADS]
        random.Random(4320261130+rep).shuffle(cases)
        expected_order.extend(cases)
    require(manifest['order'] == expected_order, 'independently reconstructed complete randomized order')
    argv = manifest['argv']
    require(('--latency' in argv) is latency, 'recorded phase argv')
    cpus = cpu_set(argv[argv.index('--cpus')+1] if '--cpus' in argv else '0')
    require(cpus == {0}, 'declared single logical CPU 0')
    if '--repetitions' in argv:
        require(argv[argv.index('--repetitions')+1] == '3', 'recorded repeat argv')
    counts = Counter(rows=len(rows), committed_source_checks=source_count, current_source_checks=source_count)
    for i, (row, case) in enumerate(zip(rows, expected_order)):
        context = f'{directory.name} row {i} {case}'
        require(row['order'] == i and all(row[k] == v for k, v in case.items()), context+' row order/case')
        verify_run(row, case, latency, cpus, counts, context)
    receipt = {'directory': str(directory.relative_to(repo)), 'head': manifest['head'],
               'manifest_sha256': digest(directory/'manifest.json'),
               'verification_sha256': digest(directory/'verification.json'),
               'runs_sha256': digest(directory/'runs.jsonl'), 'actual_binary_sha256': ELF,
               'counts': dict(counts), 'all_checks_passed': True}
    return receipt, summarize(rows, latency, 'C3 appended native shards'), manifest


def write_output(output, records, groups, controls, binding):
    output.mkdir(parents=True, exist_ok=True)
    paths = {name: output/name for name in ['c3-baseline-shards-independent-checks.json',
             'c3-baseline-shards-independent-summary.json', 'c3-baseline-shards-independent-summary.csv',
             'C3_BASELINE_SHARDS_NUMERICAL_REVIEW.md']}
    require(not any(p.exists() for p in paths.values()), 'new audit artifacts; do not overwrite earlier evidence')
    old = {(x['phase'], x['workload'], x['keys'], x['kind']): x for x in controls}
    for item in groups:
        item['cross_campaign_median_ratios'] = {}
        for kind in ['baseline', 'grouped-64']:
            ref = old[item['phase'], item['workload'], item['keys'], kind]['metrics']
            item['cross_campaign_median_ratios']['C2 '+kind+' shards16'] = {
                name: metric['median']/ref[name]['median'] for name, metric in item['metrics'].items()
                if metric['median'] is not None and ref[name]['median'] not in (None, 0)}
    summary = {'scope': 'All repeats and min/median/max; C2 ratios compare separately scheduled campaigns.',
               'groups': groups, 'archived_c2_control_groups': controls}
    paths['c3-baseline-shards-independent-summary.json'].write_text(json.dumps(summary, indent=2)+'\n')
    identity = ['campaign', 'phase', 'kind', 'shards', 'workload', 'keys', 'repetitions',
                'operations_per_repeat', 'warmup_operations', 'unit']
    fields = sorted({name for item in groups for name in item['metrics']})
    with paths['c3-baseline-shards-independent-summary.csv'].open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=identity+[name+'_'+stat for name in fields for stat in ['min','median','max']])
        writer.writeheader()
        for item in groups+controls:
            row = {name: item[name] for name in identity}
            row.update({name+'_'+stat: value[stat] for name, value in item['metrics'].items()
                        for stat in ['min','median','max']})
            writer.writerow(row)
    lines = ['# C3 native shard controls: independent numerical review', '',
        'Reviewer: `/root/lookup_controls`, non-author/non-operator of the C3 runner, native harness and Baseline. '
        'I authored strengthened Box/Arena lookup APIs and the separate census harness.', '',
        '**All 189 new native run/source/ELF/trace/arithmetic checks passed.** No benchmark was rerun. '
        'The existing independent Python integer oracle supplies trace expectations; new C3 gates and aggregations are independent code.', '',
        'Individual duration vectors were not retained. Quantile sample counts, order, method and containment in elapsed time are checked; '
        'individual nearest-rank percentile values cannot be reconstructed. At 100,000 observations the one-based P95/P99/P99.9 ranks are '
        '95,000/99,000/99,900. No repeats are pooled.', '',
        'Every table cell is median [minimum, maximum] over three repeats. CPU is process CPU nanoseconds per complete action; '
        'memory is a process endpoint, not allocator live bytes. Churn and sparse-expire are complete cycles, tx2 is a complete two-key '
        'transaction, and Baseline renewal is the existing scalar-copy update.', '',
        'C3 shard counts are randomized among themselves. C2 controls were scheduled earlier: their ratios are exploratory across campaigns, '
        'not a contemporaneous randomized comparison. #35 physical/PMU admission remains blocked. No open-loop or hardware-counter claim follows.', '']
    for record in records:
        lines.append(f"- `{record['directory']}`: {record['counts']['rows']} rows; raw SHA-256 `{record['runs_sha256']}`.")
    lines += ['', f'Actual unchanged native ELF: `{ELF}`.', '']
    index = {(x['phase'], x['keys'], x['workload'], x['kind'], x['shards']): x for x in groups+controls}
    columns = [('baseline', 16, 'C2 Baseline16'), ('grouped-64', 16, 'C2 grouped64'),
               ('baseline', 64, 'C3 Baseline64'), ('baseline', 256, 'C3 Baseline256'),
               ('baseline', 1024, 'C3 Baseline1024')]
    tables = [('throughput', n, field) for n in [4096, 65536]
              for field in ['ns_per_operation', 'cpu_ns_per_operation', 'after_rss_kib', 'after_pss_kib']]
    tables += [('latency', 65536, field) for field in ['p95_ns','p99_ns','p999_ns']]
    for phase, n, field in tables:
        lines += [f'## {phase}, {n:,} keys: {field}', '',
                  '| Workload | '+' | '.join(c[2] for c in columns)+' |',
                  '| --- | '+' | '.join(['---:']*len(columns))+' |']
        for work in WORKLOADS:
            cells = []
            for kind, shards, _ in columns:
                metric = index[phase, n, work, kind, shards]['metrics'][field]
                if metric['median'] is None:
                    cells.append('unavailable')
                else:
                    precision = 3 if field in ['ns_per_operation','cpu_ns_per_operation'] else 0
                    cells.append(f"{metric['median']:.{precision}f} [{metric['min']:.{precision}f}, {metric['max']:.{precision}f}]")
            lines.append('| '+work+' | '+' | '.join(cells)+' |')
        lines.append('')
    paths['C3_BASELINE_SHARDS_NUMERICAL_REVIEW.md'].write_text('\n'.join(lines)+'\n')
    audit = {'reviewer': 'lookup_controls; C3/native harness/Baseline non-author and non-operator',
             'script_sha256': digest(Path(__file__)), 'runs': records, 'inherited_evidence': binding,
             'independent_trace_configurations': replay.cache_info().currsize,
             'all_checks_passed': True, 'individual_latency_quantiles_reconstructed': False,
             'c3_groups': len(groups), 'c2_reference_groups': len(controls),
             'c3_metric_triplets': sum(len(x['metrics']) for x in groups),
             'artifacts': {name: digest(path) for name, path in paths.items() if 'checks.json' not in name}}
    paths['c3-baseline-shards-independent-checks.json'].write_text(json.dumps(audit, indent=2)+'\n')
    return audit


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--repo', type=Path, default=REPO)
    parser.add_argument('--output-dir', type=Path, default=Path(__file__).resolve().parent)
    args = parser.parse_args()
    repo = args.repo.resolve()
    directories = [repo/HARDWARE/'results'/name for name in
                   ['c3-baseline-shards-throughput', 'c3-baseline-shards-latency']]
    first = read_json(directories[0]/'manifest.json')
    inherited = {k: v for k, v in first['sources'].items() if k not in {RUNNER, PLAN}}
    prior, control_rows, inherited_evidence = c2_references(repo, inherited)
    binary = repo/HARDWARE/'native/target/release/paid-native-controls'
    require(digest(binary) == ELF, 'fresh actual ELF hash')
    with binary.open('rb') as stream:
        require(stream.read(4) == b'\x7fELF', 'actual ELF file magic')
    records, groups, manifests = [], [], []
    for directory in directories:
        record, summary, manifest = verify(repo, directory, prior)
        records.append(record)
        groups.extend(summary)
        manifests.append(manifest)
    require([m['latency_pass'] for m in manifests] == [False, True], 'both distinct C3 phases')
    require(manifests[0]['sources'] == manifests[1]['sources'], 'same C3 sources across phases')
    controls = []
    for latency in [False, True]:
        controls += summarize([r for flag, r in control_rows if flag == latency], latency, 'C2 archived control')
    require(len(groups) == 63 and len(controls) == 42, 'all C3 and archived control configurations')
    audit = write_output(args.output_dir, records, groups, controls,
                         {**inherited_evidence, 'c2_campaigns': prior})
    print(json.dumps({'rows': sum(r['counts']['rows'] for r in records), 'groups': len(groups),
                      'all_checks_passed': audit['all_checks_passed'], 'output_dir': str(args.output_dir)}, indent=2))


if __name__ == '__main__':
    main()
