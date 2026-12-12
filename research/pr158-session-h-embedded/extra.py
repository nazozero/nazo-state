"""Supplementary public-driver contrasts. 'owner' times consume+drop+reinsertion."""
import statistics as stats
import sys
from collections import defaultdict
from pathlib import Path
from summarize import ingest,write

p=Path(sys.argv[1])
fourth=(p/'owner-r4.jsonl').exists()
suffix = 'r4' if fourth else 'r3'
v=list(ingest([p/f'owner-{suffix}.jsonl',p/f'path-{suffix}.jsonl']))
if fourth:
    for row in ingest([p/'pressure.jsonl']):
        row['b99_ns']=row['p99']  # the client reports batch latency in nanoseconds
        v.append(row)
g=defaultdict(dict)
for d in v:
    k=(d["series"],d['op'],d['n'],d['size'])
    assert (d['arm'],d['r']) not in g[k]
    g[k][d['arm'],d['r']]=d
out=[]
for (name,op,n,size),data in sorted(g.items()):
    arms=['head','aa','carry','ledger'] if fourth else ['head','aa','stable','relay','carry']
    if name.startswith('owner-'):
        arms.insert(0,'base')
    assert set(data)=={(a,i) for a in arms for i in range(6)}
    assert len({d['work'] for d in data.values()})==1
    for m in ('qps','cpu','b99_ns','pss'):
        def values(a):
            return [data[a,i][m] for i in range(6)]
        def deltas(a,b):
            return [100*(x/y-1) for x,y in zip(values(a),values(b))]
        t=dict(family=name,op=op,n=n,size=size,metric=m)
        for a in arms:
            t[a]=stats.median(values(a))
        t['aa_abs_pct']=round(stats.median(map(abs,deltas('aa','head'))),4)
        pairs = [('ledger','carry'),('ledger','head')] if fourth else [('relay','stable'),('carry','relay'),('carry','head')]
        for a,b in pairs+([(arms[-1],'base')] if 'base' in arms else []):
            ds=deltas(a,b)
            label=a+'_vs_'+b
            t[label]=round(stats.median(ds),4)
            for i,d in enumerate(ds,1):
                t[label+'_'+str(i)]=round(d,4)
        out.append(t)
write(p/'extra.csv',out)
