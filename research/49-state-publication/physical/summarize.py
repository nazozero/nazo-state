#!/usr/bin/env python3
"""Medians over matched seeds. Ratios are direct/paired comparison."""
import collections
import json
import statistics as st
import sys
rows=[json.loads(l) for l in open(sys.argv[1])]
blocks=collections.defaultdict(dict)
for r in rows:
    blocks[(r['width'],r['groups'],r['active'],r['gc_interval'])][r['round'],r['kind']]=r
for key, data in blocks.items():
    rounds=sorted({s for s,_ in data})
    print("profile",key)
    for kind in ["direct","aligned","packed"]:
        rr=[data[i,kind] for i in rounds]
        def med(fn):
            return round(st.median(map(fn,rr)),3)
        print(kind, dict(ops_s=med(lambda r:r['ops']*1e9/r['loop_wall_ns']),
            cpu_us=med(lambda r:r['loop_cpu_ns']/r['ops']/1e3),p95_us=med(lambda r:r['p95_ns']/1e3),
            p99_us=med(lambda r:r['p99_ns']/1e3),p999_us=med(lambda r:r['p999_ns']/1e3),
            full_us=med(lambda r:r['recovery_wall_ns']/1e3),first_us=med(lambda r:r['first_wall_ns']/1e3),
            full_bytes=med(lambda r:r['recovery_bytes']),first_bytes=med(lambda r:r['first_bytes']),
            allocated_k=med(lambda r:r['allocated_bytes']/1024), logical_k=med(lambda r:r['logical_bytes']/1024),
            gcbytes=med(lambda r:r['counters'].get('gc_write_bytes',0)),rss_k=med(lambda r:r['maxrss_kib'])))
    for k in ["aligned","packed"]:
        ratios=[data[i,k]['loop_wall_ns']/data[i,'direct']['loop_wall_ns'] for i in rounds]
        print("direct throughput / "+k+" paired median",round(st.median(ratios),3),"direct wins",sum(x>1 for x in ratios),"/",len(ratios))
