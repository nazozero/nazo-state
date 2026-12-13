import json,random
rng=random.Random(158451312)
arms=['base','self','pr','roll','reuse','local']
cells=[(op,n,64) for op in ('varset','set','get','mix','mget') for n in (1,4)]
cells.extend((op,4,4096) for op in ('varset','set','get','mix'))
cells.extend((op,4,16384) for op in ('get','varset'))
for r in range(6):
    if not r%2:orders={k:rng.sample(arms,len(arms)) for k in cells}
    for k in rng.sample(cells,len(cells)):
        op,n,size=k
        for a in orders[k] if not r%2 else reversed(orders[k]):
            b={64:262144,4096:32768,16384:8192}[size]
            print(json.dumps(dict(arm=a,r=r,cell=dict(surface='native',op=op,n=n,size=size,batches=b),phase='native'),separators=(',',':')))
