#!/usr/bin/env python3
"""Summarize five independent rounds. Do not pool samples or divide instrumented/untimed rankings."""
import argparse
from collections import defaultdict
import json
from pathlib import Path
from statistics import median

def comparison(after, before, field):
    ratios = [a[field] / b[field] for a,b in zip(after,before,strict=True)]
    return {
        'median_paired_ratio': median(ratios), 'min': min(ratios), 'max': max(ratios),
        'higher':sum(r > 1 for r in ratios), 'lower':sum(r < 1 for r in ratios),
    }

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('public_dir',type=Path)
    ap.add_argument('--replacement',type=Path,
                    help='complete rerun blocks selected using the independently recorded external activity')
    a = ap.parse_args()
    directory = a.public_dir
    rows = [json.loads(line) for line in (directory/'rows.jsonl').read_text().splitlines()]
    planned = [tuple(row) for group in json.loads((directory/'plan.json').read_text())['plan'] for row in group]
    keys = ['round','workload','pass','engine']
    if [tuple(r[k] for k in keys) for r in rows] != planned:
        raise ValueError('missing, duplicate or reordered runs')
    if a.replacement:
        redo = [json.loads(line) for line in (a.replacement/'rows.jsonl').read_text().splitlines()]
        redo_plan = json.loads((a.replacement/'plan.json').read_text())['plan']
        initial_plan = json.loads((directory/'plan.json').read_text())['plan']
        if any(g not in initial_plan for g in redo_plan):
            raise ValueError('replacement must use complete original blocks')
        if [tuple(r[k] for k in keys) for r in redo] != [tuple(x) for g in redo_plan for x in g]:
            raise ValueError('replacement missing, duplicate or reordered runs')
        fixed = {tuple(r[k] for k in keys):r for r in redo}
        rows = [fixed.get(tuple(r[k] for k in keys),r) for r in rows]
    configs = defaultdict(lambda: defaultdict(list))
    for row in rows:
        if row['errors'] or not row['oracle']['passed']: raise ValueError(row)
        if row['pass']=='latency' and (row['samples'] < 100000 or row['p999_ns'] is None):
            raise ValueError('insufficient samples')
        configs[(row['workload'],row['pass'])][row['engine']].append(row)
    summary = {'n':len(rows),'method':'per-run quantities; ratios formed within same round before taking medians; memory is complete-harness sampled peak','groups':[]}
    if a.replacement:
        summary['replaced_comparison_blocks'] = [group[0][:3] for group in redo_plan]
    for (work, mode), labels in configs.items():
        fields = ['ops_s','cpu_ns_op','rss_kib','pss_kib']
        if mode == 'latency': fields.extend(['p95_ns','p99_ns','p999_ns','samples'])
        medians = {}
        for label,values in labels.items():
            assert [r['round'] for r in values] == list(range(5))
            medians[label] = {field:median([r[field] for r in values]) for field in fields}
        ratios = {
            other: {field:comparison(labels['candidate'],values,field) for field in fields if field!='samples'}
            for other,values in labels.items() if other != 'candidate'
        }
        summary['groups'].append({'workload':work,'pass':mode,'medians':medians,'candidate_over':ratios})
    (directory/'summary.json').write_text(json.dumps(summary,indent=2)+'\n')

if __name__ == '__main__':
    main()
