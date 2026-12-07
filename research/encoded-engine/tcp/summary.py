"""Flatten one raw runner JSON-lines file and report median within-round ratios.
Usage: python summary.py sample.jsonl raw.csv paired.csv
"""
import csv, json, statistics, sys
from collections import defaultdict
from pathlib import Path

rows = []
pairs = defaultdict(dict)
for line in Path(sys.argv[1]).read_text().splitlines():
    raw = json.loads(line)
    row = {}
    for field, value in raw.items():
        if isinstance(value,list):
            row.update({field+'_'+p+'_ns':v for p,v in zip(('p50','p95','p99','p999'),value)})
        else: row[field]=value
    ns = row.get('elapsed_ns', row.get('elapsed'))
    ops = row.get('ops', row.get('fast_ops',0) + row.get('slow_ops',0))
    row['throughput'] = ops*1e9/ns
    rows.append(row)
    pairs[(row['mode'],row['key'],row['pattern'])][row['round'],row['variant']] = row
with open(sys.argv[2],'w') as out:
    writer=csv.DictWriter(out,fieldnames=list(dict.fromkeys(k for row in rows for k in row)))
    writer.writeheader();writer.writerows(rows)
result=[]
for (mode,key,pattern),group in pairs.items():
    rounds=sorted({r for r,v in group})
    for metric in ['throughput','p50_ns','p99_ns','p999_ns','cpu_ns_including_warmup','pss_kib','fast_send_p99_ns','fast_sched_p99_ns','fast_sched_p999_ns','slow_sched_p99_ns','slow_sched_p999_ns']:
        if metric not in next(iter(group.values())):continue
        a=[group[r,'main'][metric] for r in rounds]
        b=[group[r,'candidate'][metric] for r in rounds]
        ratios=[y/x for x,y in zip(a,b)]
        result.append(dict(mode=mode,key=key,pattern=pattern,metric=metric,runs=len(a),
            main=statistics.median(a),candidate=statistics.median(b),ratio=statistics.median(ratios),
            min_ratio=min(ratios),max_ratio=max(ratios),candidate_gt_main=sum(y>x for x,y in zip(a,b))))
with open(sys.argv[3],'w') as out:
    w=csv.DictWriter(out,fieldnames=list(result[0]));w.writeheader();w.writerows(result)
