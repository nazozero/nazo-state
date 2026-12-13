"""Same public sampled API, include both inline and indirect owners."""
import random,json
rng=random.Random(15820261305)
arms='base anchor local self'.split()
cells=[dict(surface='native',op=op,n=n,size=b,batches=m) for op,n,b,m in
       [(op,n,64,262144) for n in (1,4) for op in ('varset','set','get','mix','mget')]
       +[('varset',4,b,262144) for b in (16,80)]
       +[(op,4,b,32768 if b==4096 else 8192) for b in (4096,16384) for op in ('varset','set','get')]]
for r in range(6):
    if not r%2:orders={str(c):rng.sample(arms,len(arms)) for c in cells}
    for c in rng.sample(cells,len(cells)):
        seq=orders[str(c)]
        for a in seq if not r%2 else seq[::-1]:print(json.dumps(dict(arm=a,r=r,cell=c,phase='native'),separators=(',',':')))
