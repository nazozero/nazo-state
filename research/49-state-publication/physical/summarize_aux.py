#!/usr/bin/env python3
import json
import statistics as st
from pathlib import Path

def read(filename):
    return [json.loads(line) for line in Path(filename).read_text().splitlines()]
def median(rows,field,factor=1):
    return round(st.median(r[field] for r in rows)/factor,3)
address=read('address.jsonl')
for mode in ['grow','reserve','initialized','hot']:
    rows=[r for r in address if r['mode']==mode]
    print(mode,dict(n=len(rows),loop_ms=median(rows,'loop_ns',1e6),setup_ms=median(rows,'setup_ns',1e6),
        cpu_ms=median(rows,'loop_cpu_ns',1e6),p99_us=median(rows,'p99_ns',1e3),setup_bytes=median(rows,'setup_bytes')))
if len(address)==32:
    for i,j in [('initialized','grow'),('hot','initialized'),('reserve','grow')]:
        aa={r['seed']:r for r in address if r['mode']==i}
        bb={r['seed']:r for r in address if r['mode']==j}
        rat=[bb[s]['loop_ns']/aa[s]['loop_ns'] for s in aa]
        print(i+'/'+j,'paired throughput ratio',round(st.median(rat),3),'wins',sum(x>1 for x in rat),'/',len(rat))
rec=read('recovery.jsonl')
for groups,active in [(8192,16),(128,128)]:
    for mode in ['dense','extent']:
        rows=[r for r in rec if (r['mode'],r['groups'])==(mode,groups)]
        if rows:
            print(groups,mode,dict(n=len(rows),wall_ms=median(rows,'wall_ns',1e6),cpu_ms=median(rows,'cpu_ns',1e6),
                 calls=median(rows,'read_calls'),bytes=median(rows,'read_bytes'),extents=median(rows,'reported_extents')))
