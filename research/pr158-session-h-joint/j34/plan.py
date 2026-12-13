import random,json
rng=random.Random(15820261303)
arms='base anchor local self near away book first'.split()
cells=[dict(surface='native',op=op,n=n,size=b,batches=262144) for op,n,b in [('varset',4,64),('varset',1,64),('varset',4,16),('varset',4,80),('set',4,64),('get',4,64),('mix',4,64),('get',1,64),('set',1,64),('mget',4,64)]]
for r in range(6):
    if not r%2:orders={str(c):rng.sample(arms,len(arms)) for c in cells}
    for c in rng.sample(cells,len(cells)):
        seq=orders[str(c)]
        for a in seq if not r%2 else seq[::-1]:print(json.dumps(dict(arm=a,r=r,cell=c,phase='native'),separators=(',',':')))
