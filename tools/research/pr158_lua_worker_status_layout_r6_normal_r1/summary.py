"""Summarize paired Lua recovery r1 cells without collapsing methods or cold/warm costs."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import statistics

from common import VERSION, write_json


def metrics(row):
    result = {name: row[name] for name in
              ('units_per_second', 'p99_us', 'cpu_ns_per_unit',
               'preparation_command_ns', 'preparation_cpu_ns', 'first_cpu_ns',
               'cold_lifecycle_cpu_ns', 'cold_lifecycle_command_ns',
               'process_cpu_before_lua_ns', 'process_cpu_through_first_ns',
               'service_startup_wall_ns', 'driver_setup_wall_ns',
               'startup_through_first_observed_wall_ns')}
    result['first_wave_max_call_ns'] = max(row['first_call_ns'])
    for phase in ('prepare_ready', 'prepared', 'first_measured', 'ready', 'measured'):
        for metric in ('rss_kib', 'pss_kib', 'peak_rss_kib', 'thread_count'):
            result[phase + '_' + metric] = row['resources'][phase][metric]
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--baseline', help='default: first declared --role')
    args = parser.parse_args()
    metadata = json.loads((args.output / 'metadata.json').read_text())
    if metadata.get('version') != VERSION or not metadata.get('complete'):
        parser.error('only a complete versioned panel can be summarized')
    baseline = args.baseline or metadata['arguments']['role'][0].split('=', 1)[0]
    roles = list(metadata['manifests'])
    if baseline not in roles:
        parser.error('unknown baseline')
    cells = {}
    for line in (args.output / 'runs.jsonl').read_text().splitlines():
        row = json.loads(line)
        key = (row['case']['id'], row['block'], row['role'])
        if key in cells:
            raise ValueError('duplicate cell: ' + str(key))
        cells[key] = row
    pairs = []
    by_case = defaultdict(list)
    blocks = range(metadata['arguments']['blocks'])
    for case in metadata['cases']:
        for block in blocks:
            parent = cells[(case['id'], block, baseline)]
            for role in roles:
                if role == baseline:
                    continue
                candidate = cells[(case['id'], block, role)]
                before, after = metrics(parent), metrics(candidate)
                ratios = {name: (after[name] / value if value is not None and value > 0
                                 and after[name] is not None else None)
                          for name, value in before.items()}
                pair = dict(case=case['id'], block=block, baseline=baseline, role=role,
                            ratios_candidate_over_parent=ratios,
                            parent=before, candidate=after,
                            p99_reportable=parent['p99_reportable'] and candidate['p99_reportable'],
                            time_targets_met=parent['time_target_met'] and candidate['time_target_met'],
                            minimum_batches_met=parent['minimum_batches_met'] and candidate['minimum_batches_met'],
                            smoke=parent['smoke'] or candidate['smoke'],
                            parent_evidence=parent['evidence_directory'],
                            candidate_evidence=candidate['evidence_directory'])
                pairs.append(pair)
                by_case[(case['id'], role)].append(pair)
    summaries = []
    for (case, role), values in sorted(by_case.items()):
        p99_reportable = all(value['p99_reportable'] for value in values)
        medians = {}
        for metric in values[0]['ratios_candidate_over_parent']:
            ratios = [value['ratios_candidate_over_parent'][metric] for value in values]
            # Preserve all raw pairs; don't select a favorable valid subset.
            medians[metric] = (statistics.median(ratios)
                               if all(value is not None for value in ratios)
                               and (metric != 'p99_us' or p99_reportable) else None)
        summaries.append(dict(case=case, baseline=baseline, role=role,
                              independent_cells_per_arm=len(values),
                              paired_ratio_medians=medians, p99_reportable=p99_reportable,
                              all_time_targets_met=all(value['time_targets_met'] for value in values),
                              smoke=any(value['smoke'] for value in values)))
    result = dict(version=VERSION, baseline=baseline, summaries=summaries, pairs=pairs,
                  note='Ratios are candidate/parent within identical cases. Throughput higher is better; time/CPU/memory lower is better. No aggregate across different methods. Cold observations are not a cold P99 or confidence interval. Null indicates unavailable/zero-denominator or unmet P99 gate, never a zero cost.')
    write_json(args.output / 'summary.json', result)
    lines = ['# Lua recovery r1 paired results', '', result['note'], '',
             '| Case | Arm | Pairs | Throughput ratio | Warm P99 ratio | CPU/unit ratio | Cold lifecycle wall ratio |',
             '| --- | --- | ---: | ---: | ---: | ---: | ---: |']
    for row in summaries:
        metrics_row = row['paired_ratio_medians']
        values = [metrics_row[name] for name in
                  ('units_per_second', 'p99_us', 'cpu_ns_per_unit', 'cold_lifecycle_command_ns')]
        display = ['unavailable' if value is None else f'{value:.4f}' for value in values]
        lines.append('| ' + ' | '.join([row['case'], row['role'], str(row['independent_cells_per_arm']), *display]) + ' |')
    (args.output / 'summary.md').write_text('\n'.join(lines) + '\n')


if __name__ == '__main__':
    main()
