import json,random
from pathlib import Path
r=random.Random(3612713)
for part in ('short','wide'):
    arms=['anchor','self','rank','decode']
    if part=='short':
        arms+=['pr','release','main']
        cells=[(op,n,64,262144) for n in [1,4] for op in ('mget','get','varset','mix')]
    else:
        cells=[('plain-%s-256'%w,4,64,max(16384,393216//w)) for w in [1,2,3,4,8,16,64]]
        cells+=[(f'{k}-{w}-256',4,64,393216//w) for k in ('mixed','binary','alias') for w in (4,16)]
        cells+=[(f'plain-4-{n}',4,64,98304) for n in (1,64,512)]
    folder=Path('wide/out' if part=='wide' else 'out')
    with (folder/'plan.txt').open('w') as f:
        for i in range(6):
            if not i%2: order={c:r.sample(arms,len(arms)) for c in cells}
            for c in r.sample(cells,len(cells)):
                op,n,size,batches=c
                for a in order[c] if not i%2 else order[c][::-1]:
                    print(json.dumps(dict(arm=a,r=i,phase=part,cell=dict(surface='native',op=op,n=n,size=size,batches=batches)),separators=(',',':')),file=f)
