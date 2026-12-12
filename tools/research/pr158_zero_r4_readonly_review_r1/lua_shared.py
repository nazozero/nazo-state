#!/usr/bin/env python3
"""Read-only revalidation and phase-aware quantification of five original Lua panels.

Only exact pinned validation/data modules are loaded. No product, Cargo, perf,
network, old runner, or original summary main() is invoked. No plan is patched.
"""
import argparse
from collections import Counter
import copy
from fractions import Fraction
import hashlib
import json
import math
from pathlib import Path
import sys
import types

SHARED_SHA = 'bd68f35e094ad7bd4b0fa7c3a5c2812c42b2364f1abc8a55bdb04ef4185295dd'
ARTIFACTS = {
    ('admission', 'memory'): [16578835678, 3389276, '817eceebd87412e0822782303abdd6ba705dbffc9d47b5914369b287877fb635'],
    ('admission', 'write'): [16578862295, 3842490, '576caed63f81cf074f2bd6af408d6d9308567fab47eca8dd045ee80b42ab9cf6'],
    ('lua-key', 'memory'): [16579035517, 3419848, '4f73f3ede27ecee42402e4cf3531b12f1e948a17a02f8755e36fbd34a9b7f16d'],
    ('lua-key', 'write'): [16579601394, 3839344, 'd9ae2c5793ad2e99feb57d2ebbbd57c3eb7c84bbedbfffeeac7d63726a62600f'],
    ('lua-key', 'sync'): [16579351560, 3769445, '90792c84eea15ca166bcf5b8e9462979fc67e914c43848323035da2f94a13b31'],
}
VERIFIERS = {'admission': 'cb84e5cb6758d19859fc2b7092291e72a16515ac510447a67c1ee5d4ba0ba2fe',
             'lua-key': 'c64488e9ffbc3efa0bb0c17854863796c78b74ee97304277ec0844d6add931b7'}
PHASES = ['prepare_ready', 'prepared', 'first_measured', 'ready', 'measured']
OLD_METRICS = ['units_per_second', 'p99_us', 'cpu_ns_per_unit', 'preparation_command_ns',
               'preparation_cpu_ns', 'first_cpu_ns', 'cold_lifecycle_cpu_ns',
               'cold_lifecycle_command_ns', 'process_cpu_before_lua_ns', 'process_cpu_through_first_ns',
               'service_startup_wall_ns', 'driver_setup_wall_ns', 'startup_through_first_observed_wall_ns',
               'first_wave_max_call_ns']
OLD_METRICS += [phase + '_' + metric for phase in PHASES
                for metric in ('rss_kib', 'pss_kib', 'peak_rss_kib', 'thread_count')]
WARM = {'throughput': 'units_per_second', 'cpu_ns': 'cpu_ns_per_unit',
        'p99_us': 'p99_us', 'rss_kib': 'measured_rss_kib', 'pss_kib': 'measured_pss_kib'}
PHASE_METRICS = ['process_cpu_before_lua_ns', 'preparation_cpu_ns', 'first_cpu_ns',
                 'cold_lifecycle_cpu_ns', 'warmup_cpu_ns', 'warm_cpu_ns',
                 'preparation_wall_ns', 'first_wave_wall_ns', 'first_wave_max_call_ns',
                 'prepare_ready_rss_kib', 'prepare_ready_pss_kib', 'prepare_ready_thread_count',
                 'first_measured_rss_kib', 'first_measured_pss_kib', 'first_measured_thread_count',
                 'measured_rss_kib', 'measured_pss_kib', 'measured_thread_count']


def need(value, message):
    if not value:
        raise ValueError(message)


def sha(path):
    with Path(path).open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def read(path):
    return json.loads(Path(path).read_text())


def ident(path):
    return dict(bytes=Path(path).stat().st_size, sha256=sha(path))


def save(path, value):
    with Path(path).open('x') as stream:
        json.dump(value, stream, indent=2, sort_keys=True, allow_nan=False)
        stream.write('\n')


def load_definitions(path, name, expected):
    data = Path(path).read_bytes()
    need(hashlib.sha256(data).hexdigest() == expected, 'pinned definition module differs: ' + str(path))
    module = types.ModuleType(name)
    module.__file__ = str(Path(path).resolve())
    exec(compile(data, str(path), 'exec'), module.__dict__)
    return module


def provenance(shared, kit, root, study, mode):
    cfg = shared.STUDIES[study]
    need(sha(kit / 'source-pins.json') == cfg['source_pins']
         and sha(kit / 'artifact-pins.json') == cfg['binding'], 'wrong original source/binding pins')
    pins = read(kit / 'source-pins.json')
    need(len(pins) == 60, 'wrong source roster')
    for name, item in pins.items():
        shared.safe_member(name)
        need(ident(kit / name) == item, 'frozen original source differs: ' + name)
    original = read(root / 'execution.json')
    need(original['complete'] is True and original['failure'] is None
         and original.get('preservation_failure') is None
         and original['helper_head'] == cfg['helper'] and original['job'] == 'lua-' + mode
         and int(original['ci']['run_id']) == cfg['run_id']
         and original['product_builds_executed'] is False
         and original['performance_accepted'] is False, 'not the original successful Lua execution')
    need(original['source_pins']['sha256'] == cfg['source_pins']
         and original['artifact_binding']['sha256'] == cfg['binding'], 'actual execution pins differ')
    runner = original['runner']
    need(runner['complete'] and runner['exit_code'] == 0 and runner['waited'] and runner['quiescent']
         and not runner['timed_out'] and runner['interruption'] is None and runner['signals'] == []
         and original['archive_policy'] == 'quiescent_raw_and_receipts', 'original runner was not quiescent')
    products, binding = read(kit / 'products.json'), read(kit / 'artifact-pins.json')
    roles = {'p0': 'parent', 'c0': cfg['candidate_role'], 'p1': 'parent'}
    builds = {}
    for product, head in [('parent', cfg['parent']), (cfg['candidate_role'], cfg['candidate'])]:
        bound = original['bound_products'][product]
        need(bound == dict(products[product], **binding['products'][product])
             and bound['source'] == head and bound['native_features'] == shared.CORE
             and bound['server_features'] == shared.SERVER, 'normal product binding differs')
        base = root / 'originals' / product / 'build'
        top, normal, controls = (read(base / name) for name in
                                ('manifest.json', 'normal-build.json', 'controls-manifest.json'))
        need(sha(base / 'manifest.json') == bound['manifest_sha256']
             and sha(base / 'controls-manifest.json') == bound['ordinary_manifest_sha256']
             and top['base'] == normal, 'original normal-build identity differs')
        stages = read(base / 'execution.json')
        need(stages['complete'] and stages['failure'] is None and len(stages['stages']) == 10
             and all(s['complete'] and s['returncode'] == 0 and s['error'] is None
                     and s['cleanup']['waited'] and s['cleanup']['group_absent'] for s in stages['stages']),
             'normal build stages differ')
        for role, selected in roles.items():
            if selected != product:
                continue
            local = read(root / ('lua-' + role + '.json'))
            reverse = copy.deepcopy(local)
            for name in reverse['binaries']:
                need(reverse['binaries'][name]['sha256'] == top['binaries'][name]['sha256']
                     and reverse['binaries'][name]['bytes'] == top['binaries'][name]['bytes'],
                     'localized Lua ELF anchor differs')
                reverse['binaries'][name]['path'] = top['binaries'][name]['path']
            for field in ('base_manifest_path', 'preclean_receipt_path',
                          'controls_manifest_path', 'controls_manifest_sha256'):
                reverse[field] = top[field]
            need(reverse == top, 'localized manifest changed more than the original allowed fields')
            for field, name in [('base_manifest', 'base_manifest-' + role + '.json'),
                                ('preclean_receipt', 'preclean_receipt-' + role + '.json'),
                                ('controls_manifest', 'ordinary-' + role + '.json')]:
                need(sha(root / name) == local[field + '_sha256'], 'localized retained companion differs')
        builds[product] = dict(source=head, tree=bound['tree'], manifest_sha256=bound['manifest_sha256'],
                               features=dict(native=shared.CORE, server=shared.SERVER),
                               ELF_body_scope='Original import/body proof inherited; no new ELF execution or body scan.')
    plan = read(root / 'plan.json')
    spec = read(kit / 'plan.json')['jobs']['lua-' + mode]
    need(plan['roles'] == roles and plan['family'] == 'lua' and plan['job'] == 'lua-' + mode
         and plan['cases'] == spec['cases'] and all(c['mode'] == mode for c in plan['cases'])
         and plan['parameters'] == spec['parameters'] and plan['expected_cells'] == spec['expected_cells'] == 180
         and plan['order'] == read(kit / 'expected-orders.json')['lua-' + mode]
         and plan['case_budgets'] == read(kit / 'case-budgets.json')['lua-' + mode]
         and plan['measurement_sources'] == read(kit / 'measurement-sources.json')['lua']
         and plan['command'] == runner['command'], 'original Lua plan/order/budget differs')
    for role in roles:
        need(plan['localized_binaries'][role] == read(root / ('lua-' + role + '.json'))['binaries'],
             'plan binary identities differ from retained local manifests')
    for name in plan['localized_binaries']['p0']:
        a, b = (plan['localized_binaries'][role][name] for role in ('p0', 'p1'))
        need({k: v for k, v in a.items() if k != 'path'} ==
             {k: v for k, v in b.items() if k != 'path'}, 'A/A parent is not the exact same ELF')
    return cfg, pins, original, plan, builds


def original_validator(shared, kit, root, study, pins, plan):
    common = load_definitions(kit / 'builder/common.py', '_exact_lua_data_common',
                              pins['builder/common.py']['sha256'])
    # Both source files have already been checked against their original source-pins.
    view = shared.ReadOnlyView(root, plan)
    view.exact = {plan['localized_manifests'][role]: 'lua-' + role + '.json'
                  for role in ('p0', 'c0', 'p1')}
    VPath = view.path_type()
    shim = types.ModuleType('artifact_import')
    shim.require = need
    shim.read = lambda p: json.loads(VPath(p).read_text())
    shim.sha = lambda p: hashlib.sha256(VPath(p).read_bytes()).hexdigest()
    shim.identity = lambda p: dict(path=str(VPath(p)), bytes=len(VPath(p).read_bytes()),
                                   sha256=hashlib.sha256(VPath(p).read_bytes()).hexdigest())
    shim.builder_common = common
    names = ('artifact_import', 'verify_ordinary')
    missing = object()
    previous = {name: sys.modules.get(name, missing) for name in names}
    try:
        sys.modules['artifact_import'] = shim
        ordinary = load_definitions(kit / 'verify_ordinary.py', '_exact_lua_server_checks', shared.VERIFY_SHA)
        ordinary.Path = VPath
        sys.modules['verify_ordinary'] = ordinary
        verifier = load_definitions(kit / 'verify_lua.py', '_exact_lua_validator', VERIFIERS[study])
        verifier.Path = VPath
    finally:
        for name in names:
            if previous[name] is missing:
                sys.modules.pop(name, None)
            else:
                sys.modules[name] = previous[name]
    contracts = [common.comparison_contract(read(root / ('lua-' + role + '.json')))
                 for role in ('p0', 'c0', 'p1')]
    need(contracts[0] == contracts[1] == contracts[2], 'actual normal feature/profile contracts differ')
    verdict = verifier.verify_panel(VPath(view.panel), plan)
    return verdict, dict(panel=view.panel, exact_manifests=view.exact, members_read=sorted(view.reads),
                         original_absolute_strings_preserved=True, plan_modified=False)


def fraction(value):
    return None if value is None else Fraction(str(value))


def close(a, b):
    return a is b if a is None or b is None else math.isclose(float(a), float(b), rel_tol=2e-12, abs_tol=1e-9)


def calculate(shared, root, rows):
    measured, row_index, low, cap_hits, observations = {}, {}, [], [], []
    for row in rows:
        case, block, role = row['case']['id'], row['block'], row['role']
        idx = (case, block, role)
        need(idx not in measured, 'duplicate original cell')
        directory = root / 'raw/panel/cells' / f'{block:04d}-{role}-{case}'
        hist = Counter()
        for i, sample in enumerate(row['samples']):
            for line in (directory / 'hist' / str(i)).read_text().splitlines():
                ns, count = map(int, line.split())
                hist[ns] += count
            if sample['batches'] < 10000:
                low.append(dict(case=case, block=block, role=role, client=i, batches=sample['batches']))
            flags = {key: sample[key] for key in ('batch_cap_hit', 'request_cap_hit', 'hard_time_hit')}
            if any(flags.values()):
                cap_hits.append(dict(case=case, block=block, role=role, client=i,
                                     batches=sample['batches'], seconds=sample['seconds'], flags=flags))
        need(sum(hist.values()) == row['batches'], 'independent histogram denominator differs')
        resources = row['resources']
        cpu = {phase: resources[phase]['cpu_ns'] for phase in PHASES}
        values = {name: fraction(row[name]) for name in OLD_METRICS
                  if name in row}
        values.update(units_per_second=Fraction(row['units']) / fraction(row['seconds']),
                      cpu_ns_per_unit=Fraction(cpu['measured'] - cpu['ready'], row['units']),
                      p99_us=shared.quantile(hist, 99),
                      preparation_command_ns=Fraction(sum(s['preparation_ns'] for s in row['samples'])),
                      preparation_cpu_ns=Fraction(cpu['prepared'] - cpu['prepare_ready']),
                      first_cpu_ns=Fraction(cpu['first_measured'] - cpu['prepared']),
                      cold_lifecycle_cpu_ns=Fraction(cpu['first_measured'] - cpu['prepare_ready']),
                      process_cpu_before_lua_ns=Fraction(cpu['prepare_ready']),
                      process_cpu_through_first_ns=Fraction(cpu['first_measured']),
                      first_wave_max_call_ns=Fraction(max(row['first_call_ns'])),
                      cold_lifecycle_command_ns=(Fraction(row['samples'][0]['preparation_ns'] +
                                                         row['samples'][0]['first_ns']) if row['clients'] == 1 else None),
                      startup_through_first_observed_wall_ns=Fraction(
                          (row['service_startup_wall_ns'] or 0) + row['driver_setup_wall_ns'] +
                          row['phase_wall_ns']['preparation'] + row['phase_wall_ns']['first']),
                      warmup_cpu_ns=Fraction(cpu['ready'] - cpu['first_measured']),
                      warm_cpu_ns=Fraction(cpu['measured'] - cpu['ready']),
                      preparation_wall_ns=Fraction(row['phase_wall_ns']['preparation']),
                      first_wave_wall_ns=Fraction(row['phase_wall_ns']['first']),
                      warm_phase_wall_ns=Fraction(row['phase_wall_ns']['warm']))
        for phase in PHASES:
            for metric in ('cpu_ns', 'rss_kib', 'pss_kib', 'peak_rss_kib', 'thread_count'):
                values[phase + '_' + metric] = fraction(resources[phase][metric])
        for name in OLD_METRICS:
            expected = (max(row['first_call_ns']) if name == 'first_wave_max_call_ns'
                        else row[name] if name in row
                        else next(resources[p][name[len(p) + 1:]] for p in PHASES if name.startswith(p + '_')))
            need(close(values[name], expected), 'independent phase/rate mismatch: ' + name)
        need(close(shared.quantile(hist, 50), row['p50_us']), 'independent raw P50 mismatch')
        measured[idx], row_index[idx] = values, row
        transitions = []
        for before, after in zip(PHASES, PHASES[1:]):
            transitions.append(dict(before=before, after=after, differences={
                metric: resources[after][metric] - resources[before][metric]
                for metric in ('cpu_ns', 'rss_kib', 'pss_kib', 'peak_rss_kib', 'thread_count')}))
        observations.append(dict(case=case, block=block, role=role,
            values={name: None if value is None else float(value) for name, value in values.items()},
            resources=resources, transitions=transitions, phase_wall_ns=row['phase_wall_ns'],
            first_call_ns=row['first_call_ns'], cold_sample_kind=row['cold_sample_kind'],
            client_samples=row['samples'], batches=row['batches'], units=row['units'],
            seconds=row['seconds'], wal_file_bytes=row['wal_file_bytes'], limits=row['limits'],
            reopen_kind=row['reopen_kind'], evidence_directory=row['evidence_directory']))
    comparisons, adverse, consistent = [], [], []
    cases = sorted({idx[0] for idx in measured})
    for case in cases:
        for baseline, candidate in [('p0', 'c0'), ('p1', 'c0'), ('p0', 'p1')]:
            item = dict(case=case, baseline=baseline, candidate=candidate,
                        exact_ELF_AA=(baseline, candidate) == ('p0', 'p1'), metrics={})
            for metric in measured[case, 0, baseline]:
                before = [measured[case, b, baseline][metric] for b in range(3)]
                after = [measured[case, b, candidate][metric] for b in range(3)]
                ratios = [v / u if u is not None and u > 0 and v is not None else None
                          for u, v in zip(before, after)]
                deltas = [v - u if u is not None and v is not None else None for u, v in zip(before, after)]
                bad = [b for b, (u, v) in enumerate(zip(before, after)) if u is not None and v is not None
                       and (v < u if metric == 'units_per_second' else v > u)]
                item['metrics'][metric] = dict(
                    baseline=[None if v is None else float(v) for v in before],
                    candidate=[None if v is None else float(v) for v in after],
                    blocks_pct=[None if r is None else float(100 * (r - 1)) for r in ratios],
                    median_pct=(float(100 * (sorted(ratios)[1] - 1)) if all(r is not None for r in ratios) else None),
                    blocks_delta=[None if v is None else float(v) for v in deltas],
                    median_delta=(float(sorted(deltas)[1]) if all(v is not None for v in deltas) else None),
                    adverse_blocks=bad)
                if bad:
                    adverse.append(dict(case=case, contrast=candidate + '/' + baseline,
                                        metric=metric, **item['metrics'][metric]))
            comparisons.append(item)
    lookup = {(c['case'], c['baseline'], c['candidate']): c for c in comparisons}
    for case in cases:
        for metric in measured[case, 0, 'p0']:
            if all(len(lookup[case, parent, 'c0']['metrics'][metric]['adverse_blocks']) == 3 for parent in ('p0', 'p1')):
                consistent.append(dict(case=case, metric=metric,
                                       c0_p0=lookup[case, 'p0', 'c0']['metrics'][metric],
                                       c0_p1=lookup[case, 'p1', 'c0']['metrics'][metric]))
    verify_saved_summaries(root, measured, row_index, lookup)
    return dict(algorithm='Exact Fraction rates and phase deltas; integer cumulative raw-histogram rank; sorted three-paired-ratio median.',
                rows=len(rows), cases=len(cases), comparisons=comparisons, observations=observations,
                every_adverse_block=adverse, all_three_adverse_both_parents=consistent,
                below_10000_clients=low, cap_hits=cap_hits, original_summary_and_paired_controls_verified=True,
                performance_accepted=False)


def verify_saved_summaries(root, measured, raw, comparisons):
    summary = read(root / 'raw/panel/summary.json')
    need(summary['baseline'] == 'p0' and len(summary['pairs']) == 120
         and len(summary['summaries']) == 40, 'original Lua summary shape differs')
    seen_pairs, seen_summaries = set(), set()
    for pair in summary['pairs']:
        case, block, baseline, role = (pair[key] for key in ('case', 'block', 'baseline', 'role'))
        key = (case, block, role)
        need(baseline == 'p0' and role in ('c0', 'p1') and key not in seen_pairs, 'summary pair duplicate')
        seen_pairs.add(key)
        left, right = measured[case, block, baseline], measured[case, block, role]
        need(set(pair['parent']) == set(pair['candidate']) == set(pair['ratios_candidate_over_parent']) == set(OLD_METRICS),
             'original summary metric roster differs')
        for name in OLD_METRICS:
            need(close(pair['parent'][name], left[name]) and close(pair['candidate'][name], right[name]),
                 'original summary values differ')
            ratio = right[name] / left[name] if left[name] is not None and left[name] > 0 and right[name] is not None else None
            need(close(pair['ratios_candidate_over_parent'][name], ratio), 'original summary ratio differs')
        need(pair['parent_evidence'] == raw[case, block, baseline]['evidence_directory']
             and pair['candidate_evidence'] == raw[case, block, role]['evidence_directory']
             and pair['p99_reportable'] and pair['time_targets_met'] and pair['minimum_batches_met']
             and pair['smoke'] is False, 'original summary evidence/eligibility differs')
    for item in summary['summaries']:
        key = (item['case'], item['role'])
        need(key not in seen_summaries and item['baseline'] == 'p0'
             and item['independent_cells_per_arm'] == 3 and item['p99_reportable']
             and item['all_time_targets_met'] and item['smoke'] is False, 'summary aggregate differs')
        seen_summaries.add(key)
        expected = comparisons[item['case'], 'p0', item['role']]['metrics']
        need(set(item['paired_ratio_medians']) == set(OLD_METRICS), 'summary median roster differs')
        for name, ratio in item['paired_ratio_medians'].items():
            pct = expected[name]['median_pct']
            need(close(ratio, None if pct is None else 1 + pct / 100), 'summary paired median differs')
    saved = read(root / 'paired-controls.json')
    need(saved['complete'] is True and saved['performance_accepted'] is False
         and len(saved['comparisons']) == 60, 'original three-contrast report differs')
    seen = set()
    for item in saved['comparisons']:
        key = (item['case'], item['baseline'], item['candidate'])
        need(key not in seen and key in comparisons, 'original control comparison duplicate')
        seen.add(key)
        expected = comparisons[key]
        need(item['exact_ELF_AA'] == expected['exact_ELF_AA'] and len(item['blocks']) == 3
             and set(item['metrics']) == set(WARM), 'original control shape differs')
        for metric, translated in WARM.items():
            got = item['metrics'][metric]
            own = expected['metrics'][translated]
            need(all(close(r, 1 + p / 100) for r, p in zip(got['paired_ratios'], own['blocks_pct']))
                 and len(got['paired_ratios']) == 3
                 and close(got['median_change_pct'], own['median_pct'])
                 and close(got['median_ratio'], 1 + own['median_pct'] / 100), 'original control median differs')
            ratios = got['paired_ratios']
            need(got['improved_blocks'] == sum(r > 1 if metric == 'throughput' else r < 1 for r in ratios)
                 and got['adverse_blocks'] == sum(r < 1 if metric == 'throughput' else r > 1 for r in ratios)
                 and got['unchanged_blocks'] == sum(r == 1 for r in ratios), 'original control direction counts differ')
        for block, record in enumerate(item['blocks']):
            need(record['block'] == block, 'original control block order differs')
            for metric, translated in WARM.items():
                a, b = measured[key[0], block, key[1]][translated], measured[key[0], block, key[2]][translated]
                need(close(record['baseline'][metric], a) and close(record['candidate'][metric], b)
                     and close(record['ratios'][metric], b / a), 'original control block value differs')


def report(study, mode, result):
    lines = ['# Original successful Lua panel: ' + study + ' / ' + mode, '',
             'Read-only revalidation. Original raw inputs and plan are unchanged; no performance acceptance.',
             'Warm columns: throughput / CPU per unit / whole-batch P99 / measured RSS / measured PSS.',
             'All percentages are medians of three within-job paired ratios. Jobs are not pooled.', '',
             '| Case | c0/p0 | c0/p1 | exact ELF p1/p0 |', '|---|---|---|---|']
    pairs = {(r['case'], r['baseline'], r['candidate']): r for r in result['comparisons']}
    cases = sorted({r['case'] for r in result['comparisons']})
    def show(value):
        return 'unavailable' if value is None else f'{value:+.3f}'
    for case in cases:
        columns = [' / '.join(show(pairs[case, a, b]['metrics'][metric]['median_pct'])
                              for metric in WARM.values())
                   for a, b in [('p0', 'c0'), ('p1', 'c0'), ('p0', 'p1')]]
        lines.append('| ' + case + ' | ' + ' | '.join(columns) + ' |')
    lines += ['', '## Cold, first-use and warm phase metrics', '',
              'Each entry is c0/p0, c0/p1 and p1/p0 percent change; null retains zero/unavailable denominators.',
              'Per-block absolute values/deltas and every five-phase resource sample are retained in metrics.json.', '']
    for case in cases:
        lines.append('### ' + case)
        lines.append('')
        for metric in PHASE_METRICS:
            values = [pairs[case, a, b]['metrics'][metric] for a, b in [('p0', 'c0'), ('p1', 'c0'), ('p0', 'p1')]]
            lines.append('- ' + metric + ': ' + ' / '.join(show(v['median_pct']) for v in values)
                         + '; median absolute changes ' + ' / '.join(show(v['median_delta']) for v in values))
        lines.append('')
    lines += ['## Interpretation boundaries', '',
              '- Original validator predicates, 500 ms target, 1000 minimum, budgets, exits and reopen are unchanged.',
              '- Below 10000 batches is a separate diagnostic, not a substituted reporting floor.',
              '- TCP4 first use is one concurrent cold wave on one runtime; max(first_call_ns) is not a cold P99.',
              '- Preparation, first-use, warmup and warm intervals are separate. Cold process CPU totals include earlier process work.',
              '- Measured resources precede driver/server destruction and are not a final allocation or thread balance.',
              '- TCP CPU covers the service process; Commands/request CPU includes the embedded driver process.',
              '- Raw phases retain thread names/counts, not independent per-TID affinity observations. Original server leader affinity is validated.',
              '- Resource deltas can be signed; ratio is null for non-positive/unavailable baselines and absolute differences remain.',
              '- Original service SIGKILL versus embedded normal-exit reopen remains distinct; no power-loss claim.',
              '- All adverse blocks and both-parent consistent adverse metrics remain in metrics.json; A/A is not a significance threshold.',
              '- No cross-job or cross-source pooling, causal assignment, or acceptance is implied.']
    return '\n'.join(lines) + '\n'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--study', required=True, choices=['admission', 'lua-key'])
    parser.add_argument('--mode', required=True, choices=['memory', 'write', 'sync'])
    parser.add_argument('--shared-ordinary-helper', required=True, type=Path)
    parser.add_argument('--source-kit', required=True, type=Path)
    parser.add_argument('--artifact-zip', required=True, type=Path)
    parser.add_argument('--archive-dir', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    need((args.study, args.mode) in ARTIFACTS, 'only the five successful original Lua panels are allowed')
    root, kit, output = args.archive_dir.resolve(), args.source_kit.resolve(), args.output.resolve()
    need(not output.exists() and all(output != p and not output.is_relative_to(p)
                                    and not p.is_relative_to(output) for p in (root, kit)),
         'output overlaps immutable inputs or already exists')
    output.mkdir(parents=True)
    receipt = dict(schema='pr158-five-successful-lua-readonly-review-r1', complete=False,
                   study=args.study, mode=args.mode, product_processes=0, compiler_processes=0,
                   performance_accepted=False, original_inputs_modified=False, plan_modified=False,
                   upstream_artifact=ARTIFACTS[args.study, args.mode], helper=ident(__file__))
    try:
        artifact = ARTIFACTS[args.study, args.mode]
        need(ident(args.artifact_zip) == dict(bytes=artifact[1], sha256=artifact[2]), 'wrong original ZIP')
        shared = load_definitions(args.shared_ordinary_helper, '_exact_shared_ordinary_readonly', SHARED_SHA)
        archive_before = shared.verify_directory(root)
        cfg, pins, original, plan, builds = provenance(shared, kit, root, args.study, args.mode)
        verdict, mapping = original_validator(shared, kit, root, args.study, pins, plan)
        need(verdict == original['verification'], 'original successful verifier result did not reproduce')
        rows = [json.loads(line) for line in (root / 'raw/panel/runs.jsonl').read_text().splitlines()]
        result = calculate(shared, root, rows)
        need(shared.verify_directory(root) == archive_before, 'raw input changed during review')
        need(all(ident(kit / name) == item for name, item in pins.items()), 'source input changed during review')
        save(output / 'metrics.json', result)
        text = report(args.study, args.mode, result)
        (output / 'REPORT.md').write_text(text)
        receipt.update(complete=True, actual_rows=len(rows), original_execution=ident(root / 'execution.json'),
                       original_ci_complete=True, original_ci_failure=original['failure'],
                       original_run_id=cfg['run_id'], original_helper=cfg['helper'], archive=archive_before,
                       original_plan=ident(root / 'plan.json'), builds=builds,
                       shared_helper=ident(args.shared_ordinary_helper),
                       unaltered_validator=dict(identity=ident(kit / 'verify_lua.py'), verdict=verdict),
                       original_common=ident(kit / 'builder/common.py'), virtual_mapping=mapping,
                       metrics=ident(output / 'metrics.json'), report=ident(output / 'REPORT.md'))
        print(text, end='')
        print('LUA_READONLY_RESULT ' + json.dumps(dict(
            complete=True, study=args.study, mode=args.mode, rows=len(rows), validator=verdict,
            all_three_adverse_both_parents=result['all_three_adverse_both_parents'],
            below_10000_clients=len(result['below_10000_clients']), cap_hits=result['cap_hits'],
            products_executed=0, performance_accepted=False), sort_keys=True), flush=True)
    except BaseException as error:
        receipt['failure'] = dict(type=type(error).__name__, message=str(error))
        print('LUA_READONLY_FAILURE ' + json.dumps(receipt['failure']), flush=True)
        raise
    finally:
        save(output / 'receipt.json', receipt)


if __name__ == '__main__':
    main()
