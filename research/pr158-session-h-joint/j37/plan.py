"""Separate the exact H33 Native client from the independent width/type checks."""
from pathlib import Path
import json,random
rng=random.Random(371016)
for group in ['short','wide']:
    if group=='short':
        arms=['anchor','self','local','pr','base']
        cells=[(op,n,64,262144) for op in ('get','set','mix','mget','varset') for n in (1,4)]
        cells+= [('get',4,4096,32768),('varset',4,4096,32768)]
        path=Path('out/plan.txt')
    else:
        arms=['anchor','self','local']
        cells=[(f'{op}-{w}-256',4,64,393216//w) for op in ('mixed','binary','plain','alias') for w in (4,16)]
        cells+= [('plain-64-256',4,64,16384),('plain-4-512',4,64,98304)]
        path=Path('wide/out/plan.txt')
    with path.open('w') as f:
        for r in range(6):
            if not r%2: orders={c:rng.sample(arms,len(arms)) for c in cells}
            for c in rng.sample(cells,len(cells)):
                op,n,size,batches=c
                for a in orders[c] if not r%2 else orders[c][::-1]:
                    print(json.dumps(dict(arm=a,r=r,phase=group,cell=dict(surface='native',op=op,n=n,size=size,batches=batches)),separators=(',',':')),file=f)
