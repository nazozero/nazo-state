"""Summarize per-process medians and six within-round paired ratios."""
import csv
import json
from pathlib import Path
from statistics import median
import sys

root=Path(sys.argv[1])
for panel in ('tcp','embed'):
    source=root/(panel+'.jsonl')
    if not source.exists():
        continue
    rows=[json.loads(line) for line in source.read_text().splitlines()]
    cases={}
    for row in rows:
        if panel=='tcp':
            key=row['profile']
            n=row['ops']
            values={'ops_s':1e9*n/row['ns'],'p99_us':row['batch_p99_ns']/1e3,
                    'p999_us':row['batch_p999_ns']/1e3,'pss_kib':row['after_kib']['Pss'],
                    'cpu_ns_op':row['processes_cpu_ticks']*1e9/row['ticks_per_s']/n}
        else:
            key='/'.join(str(row[k]) for k in ['mode','work','bytes','callers'])
            values={'ops_s':row['qps'],'p99_us':row['p99_us'],'p999_us':row['p999_us'],
                    'pss_kib':row['pss_kib'],'cpu_ns_op':row['cpu_ns_op'],
                    'ack_ops_s':row['ops']*1e9/row['ack_ns']}
        slot=cases.setdefault(key,{}).setdefault(row['arm'],{})
        assert row['round'] not in slot
        slot[row['round']]=values
    with (root/(panel+'-absolute.csv')).open('w') as absolute, (root/(panel+'-paired.csv')).open('w') as paired:
        a=csv.writer(absolute,lineterminator='\n')
        b=csv.writer(paired,lineterminator='\n')
        a.writerow(['case','arm','metric','median','min','max','rounds'])
        b.writerow(['case','comparison','metric','median','min','max','ratio_gt_1','rounds'])
        for case,arms in cases.items():
            for arm,rounds in arms.items():
                assert len(rounds)==6
                metrics=next(iter(rounds.values())).keys()
                for metric in metrics:
                    vals=[r[metric] for r in rounds.values()]
                    a.writerow([case,arm,metric,*[f'{x:.6f}' for x in (median(vals),min(vals),max(vals))],len(vals)])
            for x,y in [('B','A'),('B','AA'),('AA','A')]:
                for metric in metrics:
                    ratios=[arms[x][r][metric]/arms[y][r][metric] for r in range(1,7) if arms[y][r][metric]]
                    if ratios:
                        b.writerow([case,x+'/'+y,metric,*[f'{v:.6f}' for v in (median(ratios),min(ratios),max(ratios))],
                                    sum(v>1 for v in ratios),len(ratios)])
