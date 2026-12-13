import random
from turn import panel,run
from typed_driver import run as typed
rng=random.Random(1584201)
arms=['anchor','self','direct']
assert len(panel)==9
cells=panel+[(s,16,16,64,14) for s in ('mixed16','binary16')]
for r in range(6):
    if not r%2:orders={k:rng.sample(arms,len(arms)) for k in cells}
    for k in rng.sample(cells,len(cells)):
        for a in orders[k][::-1] if r%2 else orders[k]:
            (typed if k[0] in ('mixed16','binary16') else run)(a,k,r)
