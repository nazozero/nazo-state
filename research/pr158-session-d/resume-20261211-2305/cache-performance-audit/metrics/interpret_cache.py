#!/usr/bin/env python3
"""Interpret the already verified small cache audit packet, without raw ZIP or product execution."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
import statistics

PRIMARY = {'throughput': 'commands_per_second', 'total_cpu': 'cpu_ns_per_public_command',
           'target_cpu': 'target_cpu_ns_per_public_command', 'p99': 'p99_us'}
ORDER = ['open', 'setup', 'catalog', 'preload', 'history_fill', 'history_pin', 'history_refill',
         'history_evict', 'history_flush', 'history_idle', 'history_reseed', 'cold', 'warmup',
         'measure', 'verify', 'native_verify', 'close', 'reopen', 'reopen_close']


def sha(path):
    h = hashlib.sha256()
    with Path(path).open('rb') as stream:
        for data in iter(lambda: stream.read(1024 * 1024), b''):
            h.update(data)
    return h.hexdigest()


def read(path):
    return json.loads(Path(path).read_text())


def write(path, value):
    Path(path).write_text(json.dumps(value, sort_keys=True, indent=2, allow_nan=False) + '\n')


def med(values):
    return statistics.median(values) if values and all(value is not None for value in values) else None


def ratios(pairs, getter):
    return [getter(b) / getter(a) if getter(a) else None for a, b in pairs]


def percent(value):
    return 100 * (value - 1) if value is not None else None


def key(case):
    return tuple(case[field] for field in ('path', 'mode', 'workload'))


def paired(panel, case):
    observed = {row['cell']: row for row in panel['observations']}
    return [(observed[pair['parent_cell']], observed[pair['peer_cell']]) for pair in case['pairs']]


def series(pairs, getter):
    parent = [getter(a) for a, _ in pairs]
    candidate = [getter(b) for _, b in pairs]
    differences = [b - a for a, b in zip(parent, candidate)]
    return {'parent': parent, 'candidate': candidate, 'parent_median': med(parent),
            'candidate_median': med(candidate), 'paired_differences': differences,
            'paired_difference_median': med(differences)}


def snapshot_high_water(row, owner, field):
    # Observed snapshots only: this is not a process peak sampler or cache allocation meter.
    return max([row['lifecycle'][edge][owner][field] for edge in ('memory_before', 'memory_after')]
               + [phase[edge][owner][field] for phase in row['phases'].values()
                  for edge in ('memory_before', 'memory_after')])


def csv_file(path, rows):
    fields = list(rows[0])
    with path.open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=fields)
        writer.writeheader()
        for row in rows:
            writer.writerow({name: json.dumps(value, separators=(',', ':')) if isinstance(value, (list, dict)) else value
                             for name, value in row.items()})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--packet', type=Path, required=True)
    parser.add_argument('--out', type=Path, required=True)
    args = parser.parse_args()
    packet, out = args.packet.resolve(), args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    metrics_path = packet / 'metrics/receipt.json'
    source_path = packet / 'source/receipt.json'
    summary_path = packet / 'metrics/summary.json'
    metric, source = read(metrics_path), read(source_path)
    assert metric['status'] == source['status'] == 'verified'
    assert metric['findings'] == source['findings'] == []
    assert metric['study_outcome'] == 'complete' and metric['aa_passed'] is True
    assert metric['AAcells'] == metric['ABcells'] == 384
    assert metric['manifest_sha256'] == source['metrics']['manifest_sha256']
    assert metric['protocol_canonical_sha256'] == source['metrics']['protocol_canonical_sha256']
    assert sha(summary_path) == metric['outputs']['summary.json']['sha256']
    assert summary_path.stat().st_size == metric['outputs']['summary.json']['bytes']
    summary = read(summary_path)
    panels = summary['panels']
    aa_index = {key(case['case']): case for case in panels['AA']['cases']}
    main_rows, phase_rows, ordinary, history, boundaries, tails, order_flags = [], [], [], [], [], [], []
    unequal_capacities = 0
    for ab in panels['AB']['cases']:
        case = ab['case']; aa = aa_index[key(case)]
        assert aa['aa_passed'] is True and len(aa['pairs']) == len(ab['pairs']) == 6
        ap = paired(panels['AA'], aa); bp = paired(panels['AB'], ab)
        owner = 'driver' if case['path'] == 'embedded' else 'server'
        row = dict(case)
        row['original_AA_passed'] = True
        for comparison, block in (('AA', aa), ('AB', ab)):
            for short, metric_name in PRIMARY.items():
                value = block['metrics'][metric_name]
                row[f'{comparison}_{short}_median_percent'] = percent(value['median'])
                row[f'{comparison}_{short}_ratios_6'] = value['ratios']
                row[f'{comparison}_{short}_parent_median'] = value['parent_median']
                row[f'{comparison}_{short}_peer_median'] = value['peer_median']
                for first in ('parent', 'peer'):
                    ratio = block['order_sensitivity']['metrics'][metric_name][first + '_first']['median']
                    row[f'{comparison}_{short}_{first}_first_ratio'] = ratio
                    if comparison == 'AA':
                        gate = aa['aa_original_gates'][metric_name]
                        if not gate['lower'] <= ratio <= gate['upper']:
                            order_flags.append({'case': case, 'metric': metric_name, 'first': first, 'median': ratio,
                                                'bounds': [gate['lower'], gate['upper']], 'posthoc_only': True})
        row['AB_throughput_faster_pairs'] = sum(value > 1 for value in ab['metrics'][PRIMARY['throughput']]['ratios'])
        row['AB_total_CPU_lower_pairs'] = sum(value < 1 for value in ab['metrics'][PRIMARY['total_cpu']]['ratios'])
        row['AB_P99_lower_pairs'] = sum(value < 1 for value in ab['metrics'][PRIMARY['p99']]['ratios'])
        for label, getter in (
                ('whole_driver_CPU_per_measured_ACK', lambda r: r['lifecycle']['cpu']['total'] / r['measured_commands']),
                ('whole_child_CPU_per_measured_ACK', lambda r: r['metrics']['complete_cell.children_cpu_ns'] / r['measured_commands']),
                ('whole_cell_wall_per_measured_ACK', lambda r: r['cell_lifecycle']['wall_ns'] / r['measured_commands'])):
            values = ratios(bp, getter)
            row['AB_' + label + '_ratios_6'] = values
            row['AB_' + label + '_median_percent'] = percent(med(values))
        target_pss = lambda r: r['phases']['measure']['memory_after'][owner]['pss_kib']
        aa_pss, ab_pss = series(ap, target_pss), series(bp, target_pss)
        row['AA_target_measure_PSS_differences_KiB_6'] = aa_pss['paired_differences']
        row['AB_target_measure_PSS_differences_KiB_6'] = ab_pss['paired_differences']
        row['AB_target_measure_PSS_difference_median_KiB'] = ab_pss['paired_difference_median']
        row['AB_target_measure_PSS_parent_median_KiB'] = ab_pss['parent_median']
        row['AB_target_measure_PSS_candidate_median_KiB'] = ab_pss['candidate_median']
        growth = series(bp, lambda r: target_pss(r) - r['phases']['open']['memory_after'][owner]['pss_kib'])
        row['AB_target_measure_PSS_growth_from_open_difference_median_KiB'] = growth['paired_difference_median']
        high_water = series(bp, lambda r: snapshot_high_water(r, owner, 'pss_kib'))
        row['AB_target_sampled_high_water_PSS_difference_median_KiB'] = high_water['paired_difference_median']
        counts = series(bp, lambda r: r['measured_commands'])
        row['AB_measured_commands_parent_median'] = counts['parent_median']
        row['AB_measured_commands_candidate_median'] = counts['candidate_median']
        buffers = series(bp, lambda r: r['phases']['measure']['retained_samples_bytes'])
        unequal_capacities += sum(value != 0 for value in buffers['paired_differences'])
        row['AB_measure_buffer_capacity_parent_median_bytes'] = buffers['parent_median']
        row['AB_measure_buffer_capacity_candidate_median_bytes'] = buffers['candidate_median']
        main_rows.append(row)

        for name in ORDER:
            if name not in bp[0][0]['phases']:
                continue
            phase = dict(case, phase=name)
            for label, getter in (
                    ('wall_ns', lambda r: r['phases'][name]['wall_ns']),
                    ('commands', lambda r: r['phases'][name]['commands']),
                    ('successful_lua_commands', lambda r: r['phases'][name]['successful_lua_commands']),
                    ('unique_CPU_ns', lambda r: r['phases'][name]['cpu']['total']),
                    ('target_CPU_ns', lambda r: r['phases'][name]['cpu']['target']),
                    ('driver_CPU_ns', lambda r: r['phases'][name]['cpu']['driver']),
                    ('sample_capacity_bytes', lambda r: r['phases'][name]['retained_samples_bytes'])):
                values = series(bp, getter)
                phase[label + '_parent_median'] = values['parent_median']
                phase[label + '_candidate_median'] = values['candidate_median']
                phase[label + '_paired_difference_median'] = values['paired_difference_median']
            phase['wall_ratio_median'] = med(ratios(bp, lambda r: r['phases'][name]['wall_ns']))
            phase['unique_CPU_ratio_median'] = med(ratios(bp, lambda r: r['phases'][name]['cpu']['total']))
            phase['target_CPU_ratio_median'] = med(ratios(bp, lambda r: r['phases'][name]['cpu']['target']))
            for edge in ('memory_before', 'memory_after'):
                for process in ('driver', 'server'):
                    for field in ('rss_kib', 'pss_kib', 'threads'):
                        prefix = f'{edge}_{process}_{field}'
                        if case['path'] == 'embedded' and process == 'server':
                            phase[prefix + '_parent_median'] = None
                            phase[prefix + '_candidate_median'] = None
                            phase[prefix + '_paired_difference_median'] = None
                        else:
                            values = series(bp, lambda r: r['phases'][name][edge][process][field])
                            phase[prefix + '_parent_median'] = values['parent_median']
                            phase[prefix + '_candidate_median'] = values['candidate_median']
                            phase[prefix + '_paired_difference_median'] = values['paired_difference_median']
            phase_rows.append(phase)

        if case['mode'] == 'memory' and case['workload'] in ('cache_get', 'cache_get_catalog'):
            ordinary.append({'case': case, 'measured_commands': counts, 'sample_capacity_bytes': buffers,
                'target_PSS_KiB': ab_pss, 'AA_target_PSS_KiB': aa_pss,
                'target_PSS_growth_from_open': growth,
                'sample_bytes_at_cold': [a['phases']['cold']['retained_samples_bytes'] for a, b in bp],
                'initialized_16_byte_records_delta_KiB': [value * 16 / 1024 for value in counts['paired_differences']],
                'request_mean_ns': series(bp, lambda r: r['phases']['measure']['distribution']['sum_ns'] / r['measured_commands']),
                'total_CPU_ns_per_ACK': series(bp, lambda r: r['phases']['measure']['cpu']['total'] / r['measured_commands'])})
        if case['workload'] == 'cache_history':
            stages = []
            for name in ORDER:
                if name in bp[0][0]['phases']:
                    stages.append({'phase': name,
                        'target_PSS_KiB': series(bp, lambda r: r['phases'][name]['memory_after'][owner]['pss_kib']),
                        'target_CPU_ns': series(bp, lambda r: r['phases'][name]['cpu']['target']),
                        'target_CPU_ratios_6': ratios(bp, lambda r: r['phases'][name]['cpu']['target']),
                        'wall_ratios_6': ratios(bp, lambda r: r['phases'][name]['wall_ns'])})
            history.append({'case': case, 'stages': stages, 'measure_PSS_growth_from_open': growth,
                'idle_after_flush_PSS_delta_KiB': [r['phases']['history_idle']['memory_after'][owner]['pss_kib']
                    - r['phases']['history_flush']['memory_after'][owner]['pss_kib'] for pair in bp for r in pair]})
        if case['workload'] in ('cache_pinned3584', 'cache_pinned3585'):
            boundaries.append({'case': case,
                'preload_target_CPU_ns': series(bp, lambda r: r['phases']['preload']['cpu']['target']),
                'preload_target_PSS_KiB': series(bp, lambda r: r['phases']['preload']['memory_after'][owner]['pss_kib']),
                'AA_measure_target_PSS_KiB': aa_pss, 'AB_measure_target_PSS_KiB': ab_pss,
                'AB_measure_PSS_growth_from_open': growth})
        if case['workload'] == 'cache_probe':
            observed = [r for pair in bp for r in pair]
            tails.append({'case': case, 'kinds': {kind: {
                'minimum_samples': min(r['phases']['measure']['kinds'][kind]['samples'] for r in observed),
                'maximum_samples': max(r['phases']['measure']['kinds'][kind]['samples'] for r in observed),
                'floor_met_windows': sum(r['phases']['measure']['kinds'][kind]['p99_reporting_floor_met'] for r in observed),
                'windows': len(observed)} for kind in observed[0]['phases']['measure']['kinds']}})
    assert len(main_rows) == 32
    csv_file(out / 'all-32-cases.csv', main_rows)
    csv_file(out / 'phase-costs.csv', phase_rows)
    totals = {'cases': 32,
              'throughput_median_positive_cases': sum(row['AB_throughput_median_percent'] > 0 for row in main_rows),
              'throughput_median_negative_cases': sum(row['AB_throughput_median_percent'] < 0 for row in main_rows),
              'all_six_throughput_faster_cases': sum(row['AB_throughput_faster_pairs'] == 6 for row in main_rows),
              'all_six_throughput_slower_cases': sum(row['AB_throughput_faster_pairs'] == 0 for row in main_rows),
              'total_CPU_median_increased_cases': sum(row['AB_total_cpu_median_percent'] > 0 for row in main_rows),
              'P99_median_increased_cases': sum(row['AB_p99_median_percent'] > 0 for row in main_rows),
              'posthoc_AA_order_strata_outside_original_bounds': len(order_flags),
              'unequal_measured_sample_capacities_AB_pairs': unequal_capacities,
              'AB_phase_rows': len(phase_rows)}
    facts = {'schema': 'pr158.cache-interpretation-derived-facts.v1', 'totals': totals,
             'ordinary_controls': ordinary, 'history': history, 'public_working_set_boundaries': boundaries,
             'per_kind_tail_floor': tails, 'posthoc_order_observations': order_flags,
             'methods': ['All percentages are medians of all six within-block ratios, not ratios of arm medians.',
                         'No AA subtraction, discarded pair, reweighted workload, retry, or changed acceptance threshold.',
                         'Whole CPU/ACK uses the primary measured ACK denominator and includes amortized setup, close and reopen; it is not pure engine CPU.',
                         'Snapshots from open are contextual within-process changes; raw PSS is also retained. No estimated cache-only RSS subtraction.',
                         'Observed snapshot high water is not the unsampled process peak or private cache capacity.',
                         '16-byte sample calculations describe initialized observer records, not a correction or allocation-only proof.']}
    write(out / 'derived-findings.json', facts)
    lines = ['| 路径 | 模式 | 工作负载 | 吞吐 Δ% | 总 CPU/命令 Δ% | 目标 CPU/命令 Δ% | P99 Δ% | 吞吐更快配对 | 全族 CPU/测量 ACK Δ% |',
             '|---|---|---|---:|---:|---:|---:|---:|---:|']
    for row in main_rows:
        lines.append('| ' + ' | '.join([row['path'], row['mode'], row['workload'].removeprefix('cache_'),
            *(f'{row["AB_" + name + "_median_percent"]:+.2f}' for name in PRIMARY),
            f'{row["AB_throughput_faster_pairs"]}/6', f'{row["AB_whole_child_CPU_per_measured_ACK_median_percent"]:+.2f}']) + ' |')
    (out / 'all-32-table.md').write_text('\n'.join(lines) + '\n')
    receipt = {'schema': 'pr158.cache-independent-interpretation.v1', 'status': 'derived',
        'verdict': 'REJECT_FROZEN_CANDIDATE_AS_GENERAL_PERFORMANCE_ADOPTION',
        'verdict_scope': 'This tested source/build pair; not a rejection of exact O(1) recency in every context or a prediction for native ThinLTO.',
        'qualified_adoption_subset': None, 'original_study_outcome': metric['study_outcome'],
        'original_AA_passed': metric['aa_passed'], 'AAcells': 384, 'ABcells': 384,
        'independent_checks': {'metrics': metric['checks'], 'source': source['checks']},
        'manifest_sha256': metric['manifest_sha256'], 'protocol_canonical_sha256': metric['protocol_canonical_sha256'],
        'source_pair': source['metrics']['source_pair'], 'original_profile': summary['original_profile'],
        'original_run_id': 48822051283, 'original_artifact_id': 16550469184, 'independent_run_id': 48845204374,
        'inputs': {str(path.relative_to(packet)): {'bytes': path.stat().st_size, 'sha256': sha(path)}
                   for path in (metrics_path, source_path, summary_path)},
        'interpreter_sha256': sha(Path(__file__)), 'totals': totals,
        'original_experiment_or_raw_archive_rerun': False,
        'numeric_thresholds_changed': False, 'AA_subtraction_used': False,
        'scope_limits': source['limits'],
        'outputs': {name: {'bytes': (out / name).stat().st_size, 'sha256': sha(out / name)}
                    for name in ('all-32-cases.csv', 'phase-costs.csv', 'derived-findings.json', 'all-32-table.md')}}
    write(out / 'interpretation-receipt.json', receipt)
    print(json.dumps({'status': 'derived', **totals,
                      'outputs': {name: item['bytes'] for name, item in receipt['outputs'].items()}}))


if __name__ == '__main__':
    main()
