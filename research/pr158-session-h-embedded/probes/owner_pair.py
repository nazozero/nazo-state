"""Matched real Native.getdel + consume + synchronous drop + insertion. Frozen H driver."""
import json,random,sys
from run import run
rng=random.Random(20261212655)
arms=[x.split(':') for x in sys.argv[1].split(',')]
work=[(n,s,256,it) for n in (1,4) for s,it in ((8,2048),(32,2048),(64,2048),(81,1536),(4096,256),(16384,64))]
for r in range(6):
    if r%2==0: orders={v:rng.sample(arms,len(arms)) for v in work}
    for v in rng.sample(work,len(work)):
        for a,mode in orders[v][::-1] if r%2 else orders[v]:
            print(json.dumps(run(a,mode,('native','take',*v),r,1),separators=(',',':')),flush=True)
