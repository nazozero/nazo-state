"""Summarize matching blocks; retain adverse pairs and small-sample warnings."""
import argparse
import csv
import json
from pathlib import Path
from statistics import median

METRICS = ['commands_per_second','p99_us','cpu_ns','rss_kib','pss_kib']


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('directory',type=Path)
    a = p.parse_args()
    meta = json.loads((a.directory/'metadata.json').read_text())
    rows = [json.loads(line) for line in (a.directory/'runs.jsonl').read_text().splitlines()]
    roles = list(meta['manifests']); baseline = roles[0]
    summaries = []
    for case in meta['cases']:
        group = [r for r in rows if [r['surface'],r['mode'],r['workload']] == case]
        if len(group) != meta['arguments']['blocks']*len(roles):
            raise ValueError('missing or duplicate rows: '+str(case))
        for role in roles[1:]:
            left = {r['block']:r for r in group if r['role'] == baseline}
            right = {r['block']:r for r in group if r['role'] == role}
            if len(left) != meta['arguments']['blocks'] or set(left) != set(right):
                raise ValueError('missing or unpaired blocks: '+str(case))
            report = dict(surface=case[0],mode=case[1],workload=case[2],baseline=baseline,candidate=role,pairs=len(left),
                          min_batches=min(c['batches'] for r in [*left.values(),*right.values()] for c in r['samples']),
                          all_minimum_batches_met=all(r['minimum_batches_met'] for r in [*left.values(),*right.values()]),
                          p99_sample_floor_met=all(c['batches'] >= 1000 for r in [*left.values(),*right.values()] for c in r['samples']),
                          all_time_targets_met=all(r['time_target_met'] for r in [*left.values(),*right.values()]),
                          correct=all(r['final_state_verified'] and (r['mode']=='memory' or r['reopen_verified']) for r in [*left.values(),*right.values()]))
            for metric in METRICS:
                ratios = [right[i][metric]/left[i][metric] for i in sorted(left)]
                report[metric] = dict(baseline_median=median(r[metric] for r in left.values()),
                                      candidate_median=median(r[metric] for r in right.values()),
                                      paired_ratios=ratios, paired_pct=(median(ratios)-1)*100,
                                      improved_pairs=sum(x>1 if metric=='commands_per_second' else x<1 for x in ratios))
            summaries.append(report)
    (a.directory/'summary.json').write_text(json.dumps(summaries,indent=2)+'\n')
    with (a.directory/'paired.csv').open('w',newline='') as f:
        fields=['surface','mode','workload','baseline','candidate','pairs','min_batches','all_minimum_batches_met','p99_sample_floor_met','all_time_targets_met','correct']
        fields += [m+'_'+suffix for m in METRICS for suffix in ('baseline_median','candidate_median','paired_pct','improved_pairs')]
        writer=csv.DictWriter(f,fieldnames=fields);writer.writeheader()
        for row in summaries:
            flat={k:v for k,v in row.items() if k not in METRICS}
            for metric in METRICS:
                flat.update({metric+'_'+k:v for k,v in row[metric].items() if k!='paired_ratios'})
            writer.writerow(flat)
    print(json.dumps(dict(scenarios=len(summaries),rows=len(rows),all_correct=all(r['correct'] for r in summaries),
                         insufficient_samples=[{k:r[k] for k in ('surface','mode','workload','candidate','min_batches')} for r in summaries if not r['p99_sample_floor_met']]),indent=2))


if __name__ == '__main__':
    main()
