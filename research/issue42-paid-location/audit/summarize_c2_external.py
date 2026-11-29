#!/usr/bin/env python3
"""Summarize already independently checked external rows; no build or replay."""
import argparse
import csv
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import statistics

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--checks', type=Path, default=HERE / 'c2-external-independent-checks.json')
    p.add_argument('--json-output', type=Path, default=HERE / 'c2-external-independent-summary.json')
    p.add_argument('--csv-output', type=Path, default=HERE / 'c2-external-independent-summary.csv')
    args = p.parse_args()
    if args.json_output.exists() or args.csv_output.exists():
        raise SystemExit('refusing to replace a previous summary')
    checked = json.loads(args.checks.read_text())
    assert checked['all_checks_passed'] and checked['independent_complete_trace_replay']
    groups = defaultdict(list)
    inputs = []
    total_rows = 0
    for matrix in checked['matrices']:
        directory = Path(matrix['directory'])
        if not directory.is_absolute():
            directory = REPO / directory
        for name, expected in [('runs.jsonl', matrix['runs_sha256']),
                               ('manifest.json', matrix['manifest_sha256']),
                               ('completion.json', matrix['completion_sha256'])]:
            assert sha(directory / name) == expected, f'changed audited input: {directory / name}'
        inputs.append(dict(campaign=directory.name, runs_sha256=matrix['runs_sha256'], rows=matrix['rows'],
                           manifest_sha256=matrix['manifest_sha256'], binary_sha256=matrix['binary_sha256']))
        for line in (directory / 'runs.jsonl').read_text().splitlines():
            row = json.loads(line)
            report = row['report']
            c, m, v, r = report['config'], report['measurement'], report['validation'], row['resources']
            key = (directory.name, matrix['mode'], c['keys'], c['payload'], c['shards'],
                   c['threads'], row['workload'], row['distribution'], row['engine'])
            ops = m['successful_operations']
            values = dict(repetition=row['repetition'], operations=ops,
                operations_per_second=m['operations_per_second'], elapsed_ns_per_operation=m['elapsed_seconds'] * 1e9 / ops,
                cpu_ns_per_operation=m['total_cpu_seconds'] * 1e9 / ops, phase_cpu_seconds=m['total_cpu_seconds'],
                phase_wall_seconds=m['elapsed_seconds'], phase_mean_cpu_cores=m['total_mean_cpu_cores'],
                before_rss_kib=m['client_before']['rss_kib'], after_rss_kib=m['client_after']['rss_kib'],
                before_pss_kib=m['client_before']['pss_kib'], after_pss_kib=m['client_after']['pss_kib'],
                input_setup_ns=report['input_setup_ns'], engine_setup_ns=v['setup_ns'],
                engine_destruction_ns=v['destruction_ns'], final_validation_ns=v['final_state']['validation_ns'],
                whole_process_cpu_seconds=r['whole_process_user_cpu_seconds'] + r['whole_process_system_cpu_seconds'],
                whole_process_wall_seconds=r['whole_process_wall_seconds'],
                sampled_tree_peak_rss_kib=r['process_tree_rss_peak_observed_kib'],
                sampled_tree_peak_pss_kib=r['process_tree_pss_peak_observed_kib'],
                wait4_maxrss_kib=r['wait4_maxrss_kib'])
            for name in ['samples', 'p50_ns', 'p95_ns', 'p99_ns', 'p999_ns', 'max_ns']:
                values[name] = m['latency'][name] if m['latency'] is not None else None
            groups[key].append(values)
            total_rows += 1
    assert total_rows == sum(x['rows'] for x in checked['matrices'])
    names = ['campaign', 'mode', 'keys', 'payload', 'shards', 'threads', 'workload', 'distribution', 'engine']
    summaries = []
    for key, repeats in sorted(groups.items()):
        repeats.sort(key=lambda x: x['repetition'])
        assert [x['repetition'] for x in repeats] == [0, 1, 2]
        ranges = {}
        for metric in repeats[0]:
            if metric == 'repetition':
                continue
            values = [x[metric] for x in repeats]
            assert all(x is None for x in values) or all(x is not None for x in values)
            ranges[metric] = None if values[0] is None else dict(min=min(values), median=statistics.median(values), max=max(values))
        summaries.append(dict(zip(names, key), repeats=repeats, ranges=ranges))
    result = dict(schema=1, scope='range summaries of all audited C2/C3 external rows; no replay or engine execution',
        checker_receipt_sha256=sha(args.checks), summarizer_sha256=sha(__file__), raw_rows=total_rows,
        summary_groups=len(summaries), inputs=inputs, summaries=summaries,
        boundaries=[
            'C2 has matched 16-shard controls; C3 Baseline is the existing 256-shard default.',
            'C3 is later same-ELF evidence, not a contemporaneous randomized comparison with C2.',
            'Tail ranges are min/median/max of three within-run pooled-worker quantiles; repeats are never pooled.',
            'Tail-pass throughput includes per-operation clocks and is not substituted for the throughput campaign.',
            'Phase CPU excludes setup/validation/drop. Whole-process CPU is separately retained.',
            'Process RSS/PSS includes engine, input tables and driver; sampled/high-water/endpoint scopes differ.',
        ])
    args.json_output.parent.mkdir(parents=True, exist_ok=True)
    args.json_output.write_text(json.dumps(result, indent=2) + '\n')
    metrics = list(summaries[0]['ranges'])
    columns = names + [f'{metric}_{stat}' for metric in metrics for stat in ['min', 'median', 'max']]
    with args.csv_output.open('w', newline='') as output:
        writer = csv.DictWriter(output, fieldnames=columns)
        writer.writeheader()
        for row in summaries:
            flat = {name: row[name] for name in names}
            for metric, values in row['ranges'].items():
                for stat in ['min', 'median', 'max']:
                    flat[f'{metric}_{stat}'] = values[stat] if values is not None else ''
            writer.writerow(flat)
    print(json.dumps(dict(raw_rows=total_rows, summary_groups=len(summaries),
                          json_output=str(args.json_output), csv_output=str(args.csv_output))))


if __name__ == '__main__':
    main()
