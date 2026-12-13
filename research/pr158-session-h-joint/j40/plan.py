from pathlib import Path
import random,json
rng=random.Random(401617)
for phase in ('on','off'):
    cells=[('varset',4,4096),('set',4,4096),('varset',1,4096),('mix',4,4096),('varset',4,64),('set',4,64),('get',4,64),('varset',4,16384)]
    cells+=[('mget',4,64),('varset',1,64)]
    arms=['anchor','self','prior','local']+(['pr'] if phase=='off' else [])
    with open(phase+'/out/plan.txt','w') as f:
        for r in range(6):
            if not r%2: orders={c:rng.sample(arms,len(arms)) for c in cells}
            for c in rng.sample(cells,len(cells)):
                op,n,size=c
                for a in orders[c] if not r%2 else orders[c][::-1]:
                    batches={64:262144,4096:32768,16384:16384}[size]
                    print(json.dumps(dict(arm=a,r=r,phase=phase,cell=dict(surface='native',op=op,n=n,size=size,batches=batches)),separators=(',',':')),file=f)
