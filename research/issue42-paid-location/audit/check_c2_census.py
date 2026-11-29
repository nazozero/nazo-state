#!/usr/bin/env python3
"""Independent C2 census audit. Reads receipts; never invokes a store or build.

No census runner, its validator, or harness verdict is used as an oracle.
General file/number helpers come from the separately hashed native audit.
"""
import argparse
from collections import Counter, defaultdict
import csv
import hashlib
import json
from pathlib import Path
import random
import statistics
import subprocess

from check_c2_native import committed_digest, digest, finite, parse_cpus, require, uint

REPO = Path(__file__).resolve().parents[3]
PREFIX = 'research/issue42-paid-location'
KINDS = ('baseline', 'box', 'arena', 'direct', 'grouped-swiss')
SHAPES = (('scalar', 4096), ('scalar', 65536), ('owned64', 4096),
          ('owned64', 65536), ('inline4096', 4096))
PHASES = ('no-store-baseline', 'construct-empty', 'insert-n',
          'insert-another-n', 'remove-all', 'drop-empty-store')
CUMULATIVE = ('alloc_calls', 'zeroed_calls', 'dealloc_calls', 'realloc_calls',
              'failed_calls', 'requested_acquired_bytes', 'requested_released_bytes')
SNAPSHOT = CUMULATIVE + ('requested_live_bytes', 'requested_peak_bytes',
                       'usable_live_bytes', 'usable_peak_bytes')


def read_json(path):
    return json.loads(path.read_text())


def verify_sources(repo, manifest):
    head = manifest['git_head']
    roots = ['src', 'research/round5-integrated/prototype', 'research/round5-integrated/arena',
             f'{PREFIX}/direct-native', f'{PREFIX}/grouped-swiss', f'{PREFIX}/hardware/census']
    tracked = subprocess.check_output(['git', 'ls-tree', '-r', '--name-only', head, '--', *roots],
                                      cwd=repo, text=True).splitlines()
    expected = {name for name in tracked if Path(name).suffix in {'.rs', '.toml', '.lock'}
                and 'target' not in Path(name).parts}
    expected.update({'Cargo.toml', 'Cargo.lock', 'benchmarks/src/resources.rs',
                     'research/round5-integrated/hardware/run_observed.py',
                     f'{PREFIX}/hardware/census_matrix.py', f'{PREFIX}/hardware/C2_CENSUS_PLAN.md',
                     f'{PREFIX}/hardware/census/README.md'})
    require(set(manifest['sources']) == expected, 'complete committed census source set')
    for relative, wanted in manifest['sources'].items():
        require(committed_digest(repo, head, relative) == wanted, 'committed source ' + relative)
        require(digest(repo / relative) == wanted, 'current source ' + relative)
    require(manifest['runner_sha256'] == manifest['sources'][f'{PREFIX}/hardware/census_matrix.py'], 'runner hash')
    require(manifest['wrapper_sha256'] == manifest['sources']['research/round5-integrated/hardware/run_observed.py'], 'wrapper hash')
    return len(expected)


def resources(value, context):
    require(set(value) == {'cpu_seconds', 'rss_kib', 'pss_kib', 'lifetime_rss_peak_kib'}, context + ' fields')
    for name, number in value.items():
        if number is not None:
            (finite if name == 'cpu_seconds' else uint)(number, context + ' ' + name)


def snapshots(a, b, previous, context):
    """Arithmetic identities at the API boundary, independent of author verdicts."""
    for label, snap in [('before', a), ('after', b)]:
        require(set(snap) == set(SNAPSHOT), context + ' snapshot fields')
        for key in SNAPSHOT:
            uint(snap[key], context + ' ' + label + ' ' + key)
        require(snap['requested_live_bytes'] == snap['requested_acquired_bytes']
                - snap['requested_released_bytes'], context + ' absolute requested conservation')
        require(snap['usable_live_bytes'] >= snap['requested_live_bytes'], context + ' usable/live bound')
        require(snap['usable_peak_bytes'] >= snap['requested_peak_bytes'], context + ' usable/peak bound')
    delta = {}
    for key in CUMULATIVE:
        require(b[key] >= a[key], context + ' cumulative phase ' + key)
        if previous is not None:
            require(a[key] >= previous[key], context + ' cumulative gap ' + key)
        delta[key + '_delta'] = b[key] - a[key]
    require(delta['failed_calls_delta'] == 0, context + ' allocation failure')
    for kind in ('requested', 'usable'):
        live, peak = kind + '_live_bytes', kind + '_peak_bytes'
        require(a[peak] == a[live], context + ' peak reset ' + kind)
        require(b[peak] >= max(a[live], b[live]), context + ' peak endpoints ' + kind)
        delta[kind + '_live_delta_bytes'] = b[live] - a[live]
        delta[kind + '_peak_above_start_bytes'] = b[peak] - a[live]
    require(delta['requested_live_delta_bytes'] == delta['requested_acquired_bytes_delta']
            - delta['requested_released_bytes_delta'], context + ' phase requested conservation')
    return delta


def phase_oracle(n):
    # Births/removals follow the declared actions, independently of Rust output.
    residents = (0, 0, n, 2 * n, 0, 0)
    operations = (0, 1, n, n, 2 * n, 1)
    births, drops = 0, 0
    expected = []
    for i, (name, live, ops) in enumerate(zip(PHASES, residents, operations)):
        before = {'births': births, 'drops': drops}
        if name in {'insert-n', 'insert-another-n'}:
            births += n
        if name == 'remove-all':
            drops += 2 * n
        sample = [0, live // 4, live // 2, 3 * live // 4, live - 1] if live else []
        validation = len(sample) + 1 if i in (1, 2, 3, 4) else 0
        expected.append({'name': name, 'operations': ops, 'resident_records': live,
                         'lifetime_before': before, 'lifetime_after': {'births': births, 'drops': drops},
                         'validation_keys': validation, 'validation_checksum': sum(k + 1 for k in sample),
                         'removed_identity_checksum': (2 * n) * (2 * n + 1) // 2 if name == 'remove-all' else 0})
    return expected


def check_observation(report, case, mode, context):
    n = case['keys']
    require(report['schema_version'] == 1 and report['kind'] == case['kind']
            and report['shape'] == case['shape'] and report['initial_keys'] == n
            and report['final_inserted_keys'] == 2 * n and report['shards'] == 16, context + ' returned configuration')
    require(report['allocator_mode'] == ('plain-system' if mode == 'plain' else 'counted-system-glibc-usable'), context + ' allocator mode')
    require(report['final_lifetime'] == {'births': 2 * n, 'drops': 2 * n}, context + ' final object lifetime')
    # Exact declared 64-bit target layouts; owned64 reports the Vec header, not 64 heap bytes.
    payload, wrapper = {'scalar': (8, 16), 'owned64': (24, 32), 'inline4096': (4096, 4104)}[case['shape']]
    require((report['payload_size_bytes'], report['native_wrapper_size_bytes']) == (payload, wrapper), context + ' actual type layouts')
    require(report['glibc_version'], context + ' GNU allocator runtime')
    phases = report['phases']
    require(len(phases) == 6, context + ' all phases')
    output = []
    previous = None
    baseline = phases[0]['allocator_after']
    for index, (phase, expected) in enumerate(zip(phases, phase_oracle(n))):
        at = context + ' ' + expected['name']
        require(all(phase[key] == value for key, value in expected.items()), at + ' independently derived state')
        uint(phase['wall_ns'], at + ' wall ns')
        uint(phase['cpu_ns'], at + ' CPU ns')
        values = {'wall_ns': phase['wall_ns'], 'process_cpu_ns': phase['cpu_ns']}
        ops = expected['operations']
        if ops:
            require(phase['wall_ns'] > 0, at + ' positive action time')
            values.update(wall_ns_per_operation=phase['wall_ns'] / ops,
                          cpu_ns_per_operation=phase['cpu_ns'] / ops,
                          operations_per_second=ops * 1e9 / phase['wall_ns'])
        for endpoint in ('before', 'after'):
            observed = phase['process_' + endpoint]
            resources(observed, at + ' process ' + endpoint)
            for key, number in observed.items():
                values['process_' + endpoint + '_' + key] = number
        coarse_before = phase['process_before']['cpu_seconds']
        coarse_after = phase['process_after']['cpu_seconds']
        if coarse_before is not None and coarse_after is not None:
            require(coarse_after >= coarse_before, at + ' coarse CPU monotonic')
        capacity = phase['capacity']
        exposed = case['kind'] in {'direct', 'grouped-swiss'} and 1 <= index <= 4
        require((capacity is not None) == exposed, at + ' exposed capacity boundary')
        if capacity is not None:
            require(capacity['resident_records'] == expected['resident_records'], at + ' capacity residents')
            for key, number in capacity.items():
                uint(number, at + ' capacity ' + key)
                values['capacity_' + key] = number
            if case['kind'] == 'direct':
                require(capacity['physical_cells'] <= capacity['cell_capacity'], at + ' direct Vec capacity')
                require(capacity['cell_capacity_bytes'] == capacity['cell_capacity'] * capacity['cell_stride_bytes'], at + ' direct capacity layout')
        a, b = phase['allocator_before'], phase['allocator_after']
        if mode == 'plain':
            require(a is None and b is None, at + ' no counted allocator in plain mode')
        else:
            values.update(snapshots(a, b, previous, at))
            for endpoint, snap in [('before', a), ('after', b)]:
                values.update({'allocator_' + endpoint + '_' + key: val for key, val in snap.items()})
            for kind in ('requested', 'usable'):
                key = kind + '_live_bytes'
                values[kind + '_after_minus_no_store_bytes'] = b[key] - baseline[key]
            previous = b
        output.append({'mode': mode, **case, 'phase': expected['name'], 'operations': ops,
                       'metrics': values})
    if case['kind'] in {'direct', 'grouped-swiss'}:
        grown, removed = phases[3]['capacity'], phases[4]['capacity']
        for key in ('physical_cells', 'cell_capacity_bytes', 'auxiliary_capacity_bytes'):
            require(grown[key] == removed[key], context + ' backing retained across remove ' + key)
        if case['kind'] == 'direct':
            require(grown['cell_capacity'] == removed['cell_capacity'], context + ' Vec capacity retained')
        # HashTable insertion capacity may change through tombstones. It is not allocated bytes.
    lifetime = {'mode': mode, **case,
                'metrics': {'action_phases_wall_ns': sum(p['wall_ns'] for p in phases[1:]),
                            'action_phases_cpu_ns': sum(p['cpu_ns'] for p in phases[1:])}}
    lifetime['metrics']['action_phases_wall_ns_per_created_value'] = lifetime['metrics']['action_phases_wall_ns'] / (2 * n)
    lifecycle = None
    if mode == 'counted':
        lifecycle = {}
        for kind in ('requested', 'usable'):
            key = kind + '_live_bytes'
            residual = phases[-1]['allocator_after'][key] - baseline[key]
            action_net = sum(p['allocator_after'][key] - p['allocator_before'][key] for p in phases[1:])
            gaps = sum(phases[i]['allocator_before'][key] - phases[i - 1]['allocator_after'][key] for i in range(1, 6))
            require(residual == action_net + gaps, context + ' action/observation residual decomposition ' + kind)
            lifecycle[kind] = {'no_store_bytes': baseline[key],
                               'after_growth_minus_no_store_bytes': phases[3]['allocator_after'][key] - baseline[key],
                               'after_remove_minus_no_store_bytes': phases[4]['allocator_after'][key] - baseline[key],
                               'after_drop_minus_no_store_bytes': residual,
                               'action_phases_net_bytes': action_net, 'observation_gaps_net_bytes': gaps,
                               'returned_to_process_baseline': residual == 0,
                               'action_phases_balanced': action_net == 0}
            lifetime['metrics'].update({kind + '_' + name: value for name, value in lifecycle[kind].items()
                                        if type(value) is int})
    return output, lifetime, lifecycle


def verify(repo, directory):
    manifest = read_json(directory / 'manifest.json')
    final = read_json(directory / 'verification.json')
    build = read_json(directory / 'build.json')
    rows = [json.loads(line) for line in (directory / 'runs.jsonl').read_text().splitlines()]
    mode = manifest['mode']
    require(mode in {'plain', 'counted'}, 'known allocation mode')
    repetitions = 3 if mode == 'plain' else 1
    require(manifest['repetitions'] == repetitions, 'repeat count')
    require(len(rows) == manifest['expected_rows'] == final['rows'] == 25 * repetitions, 'complete census row count')
    require(final['runs_sha256'] == digest(directory / 'runs.jsonl'), 'raw census digest')
    require(all(final[key] is True for key in ('sources_unchanged', 'binary_unchanged', 'runner_unchanged')), 'final binding')
    bindings = verify_sources(repo, manifest)
    require(build['returncode'] == 0 and build['command'] == manifest['build_command']
            and build['rustc'] == manifest['rustc'] and 'release: 1.100.0\n' in manifest['rustc'], 'exact successful compiler build')
    command = manifest['build_command']
    require(all(x in command for x in ['+1.100.0', '--release', '--offline', '--locked']), 'locked release build')
    require(('--features' in command) == (mode == 'counted'), 'allocator feature separation')
    if mode == 'counted':
        require(command[command.index('--features') + 1] == 'glibc-usable', 'GNU counted feature')
    binary = repo / PREFIX / 'hardware/census/target' / mode / 'release/paid-location-census'
    require(Path(manifest['binary_path']).resolve() == binary and digest(binary) == manifest['binary_sha256'], 'actual census ELF')
    with binary.open('rb') as stream:
        header = stream.read(20)
    require(header[:6] == b'\x7fELF\x02\x01' and header[18:20] == b'\x3e\x00', 'declared x86-64 little-endian layout target')
    expected_order = []
    for repetition in range(repetitions):
        group = [dict(repetition=repetition, kind=kind, shape=shape, keys=n)
                 for kind in KINDS for shape, n in SHAPES]
        random.Random(4220261201 + repetition).shuffle(group)
        expected_order.extend(group)
    require(manifest['run_order'] == expected_order, 'complete fixed shuffled case order')
    expected_sources = {str(repo / relative): value for relative, value in manifest['sources'].items()}
    argv = manifest['argv']
    cpus = parse_cpus(argv[argv.index('--cpus') + 1] if '--cpus' in argv else '0')
    require(len(cpus) == 1, 'single logical CPU')
    phases, lifetimes, balances = [], [], []
    counts = Counter(rows=len(rows), phases=6 * len(rows), committed_source_bindings=bindings,
                     current_source_bindings=bindings)
    for order, (row, case) in enumerate(zip(rows, expected_order)):
        at = f'{mode} row {order} {case}'
        require(row['order'] == order and row['mode'] == mode
                and all(row[k] == v for k, v in case.items()), at + ' configuration')
        receipt = row['receipt']
        require(row['launcher_returncode'] == receipt['exit_code'] == 0
                and receipt['timed_out'] is False, at + ' process status')
        require(receipt['binary_sha256_before'] == receipt['binary_sha256_after'] == manifest['binary_sha256'], at + ' process ELF')
        require(receipt['source_sha256_before'] == receipt['source_sha256_after'] == expected_sources, at + ' all process source bindings')
        require(receipt['wrapper_sha256'] == manifest['wrapper_sha256'], at + ' wrapper binding')
        require(receipt['requested_logical_cpus'] == sorted(cpus), at + ' requested affinity')
        observed_affinity = receipt['initial_observed_affinity']
        if observed_affinity is None:
            counts['missing_observed_affinity_rows'] += 1
        else:
            require(parse_cpus(observed_affinity) == cpus, at + ' observed affinity')
        require(row['command'][-5:] == [str(binary), case['kind'], case['shape'], str(case['keys']), '16'], at + ' launched command')
        require(receipt['command'] == row['command'][-5:], at + ' observed command')
        for key in ('whole_process_wall_seconds', 'whole_process_user_cpu_seconds', 'whole_process_system_cpu_seconds'):
            finite(receipt[key], at + ' ' + key)
        for key in ('resource_samples', 'wait4_maxrss_kib', 'minor_faults', 'major_faults',
                    'voluntary_context_switches', 'involuntary_context_switches'):
            uint(receipt[key], at + ' ' + key)
        checked, lifetime, balance = check_observation(row['observation'], case, mode, at)
        require(receipt['whole_process_wall_seconds'] >= lifetime['metrics']['action_phases_wall_ns'] / 1e9, at + ' enclosing process time')
        lifetime['metrics'].update({key: receipt[key] for key in
            ('whole_process_wall_seconds', 'whole_process_user_cpu_seconds', 'whole_process_system_cpu_seconds',
             'wait4_maxrss_kib', 'minor_faults', 'major_faults', 'voluntary_context_switches', 'involuntary_context_switches')})
        phases.extend(checked)
        lifetimes.append(lifetime)
        if balance is not None:
            balances.append({**case, 'balance': balance})
            counts['requested_phase_conservation_checks'] += 6
            counts['usable_bound_and_peak_checks'] += 6
        counts['independent_phase_state_checks'] += 6
    record = {'mode': mode, 'directory': str(directory.relative_to(repo)), 'head': manifest['git_head'],
              'manifest_sha256': digest(directory / 'manifest.json'), 'build_sha256': digest(directory / 'build.json'),
              'verification_sha256': digest(directory / 'verification.json'), 'runs_sha256': digest(directory / 'runs.jsonl'),
              'actual_binary_sha256': manifest['binary_sha256'], 'counts': dict(counts),
              'all_checks_passed': True, 'author_validation_used_as_oracle': False}
    return record, phases, lifetimes, balances, manifest


def summarize(items, include_phase):
    buckets = defaultdict(list)
    identity = ['mode', 'kind', 'shape', 'keys'] + (['phase'] if include_phase else [])
    for item in items:
        buckets[tuple(item[k] for k in identity)].append(item)
    output = []
    for key, group in sorted(buckets.items()):
        repeats = sorted(group, key=lambda item: item['repetition'])
        expected = [0, 1, 2] if key[0] == 'plain' else [0]
        require([x['repetition'] for x in repeats] == expected, 'retained complete repetitions')
        stats = {}
        for field in sorted({field for x in repeats for field in x['metrics']}):
            values = [x['metrics'][field] for x in repeats if x['metrics'][field] is not None]
            stats[field] = {'observations': len(values), 'min': min(values) if values else None,
                            'median': statistics.median(values) if values else None, 'max': max(values) if values else None}
        output.append({**dict(zip(identity, key)), 'repetitions': len(repeats), 'metrics': stats,
                       'repeats': [{'repetition': x['repetition'], 'metrics': x['metrics']} for x in repeats]})
    return output


def codegen(repo, manifests):
    path = repo / PREFIX / 'hardware/codegen-c2-census.json'
    receipt = read_json(path)
    findings = []
    for manifest in manifests:
        mode = manifest['mode']
        archived = next(x for x in receipt['binaries'] if x['mode'] == mode)
        require(archived['elf_sha256'] == manifest['binary_sha256'], 'census codegen artifact identity')
        binary = Path(manifest['binary_path'])
        assembly = subprocess.check_output(['objdump', '-d', '-C', str(binary)], text=True)
        for item in archived['paths']:
            start = assembly.index(item['header'])
            end = assembly.find('\n\n', start)
            block = assembly[start:end]
            for line in item['calls'] + item['atomic_lifetime_lines']:
                require(line in block, 'archived call/lifetime instruction remains in actual ELF')
        require('paid_location_census::BIRTHS' in assembly and 'paid_location_census::DEATHS' in assembly,
                'real object lifetime symbols in actual linked code')
        usable = 'malloc_usable_size' in assembly
        require(usable == archived['allocator_usable_symbol_present'] == (mode == 'counted'), 'usable instrumentation separated')
        findings.append({'mode': mode, 'actual_binary_sha256': digest(binary),
                         'archived_paths_checked': len(archived['paths']),
                         'recorded_calls_and_lifetime_instructions_present': True,
                         'usable_instrumentation_present': usable})
    return {'receipt_sha256': digest(path), 'binaries': findings,
            'scope': 'Static actual linked paths; no retired-instruction or bytes-moved counter claim.'}


def write_outputs(output, phases, lifetimes, balances, audit):
    output.mkdir(parents=True, exist_ok=True)
    js = output / 'c2-census-independent-summary.json'
    cs = output / 'c2-census-independent-summary.csv'
    md = output / 'C2_CENSUS_NUMERICAL_REVIEW.md'
    js.write_text(json.dumps({'phase_groups': phases, 'lifecycle_groups': lifetimes,
        'counted_process_balances': balances,
        'scope': 'Three plain repeats with complete min/median/max; counted single-repeat allocation diagnostics only.'}, indent=2) + '\n')
    fields = sorted({k for row in phases for k in row['metrics']})
    identity = ['mode', 'kind', 'shape', 'keys', 'phase', 'repetitions']
    with cs.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=identity +
            [field + '_' + stat for field in fields for stat in ('min', 'median', 'max')])
        writer.writeheader()
        for item in phases:
            row = {key: item[key] for key in identity}
            row.update({field + '_' + stat: stats[stat] for field, stats in item['metrics'].items()
                        for stat in ('min', 'median', 'max')})
            writer.writerow(row)
    lines = ['# C2 census independent numerical review', '',
        'Reviewer: `/root/direct_native`, non-author/non-operator of the census and matrix; '
        'author of the direct-native engine. No store execution or build was run by this audit.', '',
        '**All 100 process receipts and 600 phase records passed independent source/ELF, '
        'state, lifetime and accounting checks.** The auditor does not use the author validator '
        'or its success flag as an oracle. Both exact artifacts and every bound source were rehashed; '
        'the declared phase action sequence independently determines object and key states.', '',
        'Plain tables contain all three repeats as **median [minimum, maximum]**. Counted rows '
        'have one diagnostic repeat; their timing does not establish engine performance. The sum '
        'of the five action phases includes real constructor/growth/removal/Drop work and clock '
        'bracketing, excludes the no-store baseline and excludes inter-phase validation/procfs work. '
        'It is not whole-process wall time and estimates no operation-latency percentile.', '',
        'Requested/usable allocator bytes, public capacity and RSS/PSS are different observations. '
        'Residual live bytes are decomposed into action-phase net change and inter-phase observation '
        'net change; nonzero residuals are retained. An exact zero is reported as observed, not assumed. '
        'Allocator peaks describe API-visible blocks, excluding internal realloc overlap. '
        'Payload checks cover five declared live keys at insertion endpoints; every removed identity '
        'is checked, but no claim of complete all-key payload-byte validation follows.', '',
        'The experiment remains an exploratory Linux GNU guest observation under blocked #35 '
        'physical/PMU admission. Counted glibc usable sizes use the declared un-interposed System premise.', '']
    for run in audit['runs']:
        lines.append(f"- `{run['mode']}`: {run['counts']['rows']} rows; ELF `{run['actual_binary_sha256']}`; raw `{run['runs_sha256']}`.")
    lookup = {(x['mode'], x['kind'], x['shape'], x['keys'], x['phase']): x for x in phases}
    for shape, keys in SHAPES:
        lines += ['', f'## Plain {shape}, initial N={keys:,}: phase wall ns per operation', '',
                  '| Phase | ' + ' | '.join(KINDS) + ' |',
                  '| --- | ' + ' | '.join(['---:'] * len(KINDS)) + ' |']
        for phase in PHASES[1:]:
            cells = []
            for kind in KINDS:
                stat = lookup['plain', kind, shape, keys, phase]['metrics']['wall_ns_per_operation']
                cells.append(f"{stat['median']:.3f} [{stat['min']:.3f}, {stat['max']:.3f}]")
            lines.append('| ' + phase + ' | ' + ' | '.join(cells) + ' |')
    lines += ['', '## Counted requested/usable live-byte balances', '',
              'All columns below subtract that process\'s no-store baseline. `Action net` sums '
              'only the five actual action intervals; the remaining difference is the observed '
              'inter-phase net. None of these live endpoints is the peak.', '',
              '| Kind | Shape | Initial N | Requested after growth | Requested after remove | Requested after Drop | Requested action net | Usable after growth | Usable after remove | Usable after Drop | Usable action net |',
              '| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |']
    for row in sorted(balances, key=lambda x: (x['shape'], x['keys'], x['kind'])):
        r, u = row['balance']['requested'], row['balance']['usable']
        values = [r[k] for k in ('after_growth_minus_no_store_bytes', 'after_remove_minus_no_store_bytes',
                                 'after_drop_minus_no_store_bytes', 'action_phases_net_bytes')]
        values += [u[k] for k in ('after_growth_minus_no_store_bytes', 'after_remove_minus_no_store_bytes',
                                  'after_drop_minus_no_store_bytes', 'action_phases_net_bytes')]
        lines.append('| ' + ' | '.join(map(str, [row['kind'], row['shape'], row['keys'], *values])) + ' |')
    md.write_text('\n'.join(lines) + '\n')
    return {'phase_groups': len(phases), 'lifecycle_groups': len(lifetimes),
            'json_sha256': digest(js), 'csv_sha256': digest(cs), 'review_sha256': digest(md)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', nargs='*', type=Path)
    parser.add_argument('--repo', type=Path, default=REPO)
    parser.add_argument('--output-dir', type=Path, default=Path(__file__).resolve().parent)
    args = parser.parse_args()
    repo = args.repo.resolve()
    directories = args.directory or [repo / PREFIX / 'hardware/results' / name
                                    for name in ('c2-census-plain', 'c2-census-counted')]
    require(len(directories) == 2, 'complete plain and counted inputs required')
    records, phases, lifetimes, balances, manifests = [], [], [], [], []
    for directory in directories:
        record, ps, ls, bs, manifest = verify(repo, directory.resolve())
        records.append(record); phases.extend(ps); lifetimes.extend(ls); balances.extend(bs); manifests.append(manifest)
    require({x['mode'] for x in manifests} == {'plain', 'counted'}, 'both distinct allocator modes')
    require(manifests[0]['sources'] == manifests[1]['sources'], 'same-source separate allocator artifacts')
    require(manifests[0]['binary_sha256'] != manifests[1]['binary_sha256'], 'distinct allocator ELF artifacts')
    audit = {'reviewer': 'direct_native; census and runner non-author/non-operator; direct engine author',
             'script_sha256': digest(Path(__file__)),
             'general_audit_helper_sha256': digest(Path(__file__).with_name('check_c2_native.py')),
             'runs': records, 'codegen': codegen(repo, manifests), 'all_checks_passed': True,
             'author_validation_used_as_oracle': False, 'latency_percentiles_estimated': False,
             'counted_baseline_returns': {kind: sum(x['balance'][kind]['returned_to_process_baseline'] for x in balances)
                                          for kind in ('requested', 'usable')},
             'counted_action_balances': {kind: sum(x['balance'][kind]['action_phases_balanced'] for x in balances)
                                         for kind in ('requested', 'usable')}}
    audit['summary'] = write_outputs(args.output_dir, summarize(phases, True), summarize(lifetimes, False), balances, audit)
    path = args.output_dir / 'c2-census-independent-checks.json'
    path.write_text(json.dumps(audit, indent=2) + '\n')
    print(json.dumps({'checks': str(path), 'rows': 100, 'phases': 600, 'all_checks_passed': True,
                      'baseline_returns': audit['counted_baseline_returns']}, indent=2))


if __name__ == '__main__':
    main()
