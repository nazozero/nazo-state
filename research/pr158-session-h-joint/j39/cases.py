import random
from turn import panel,run
rng=random.Random(1583901)
arms=['anchor','self','first','base']
assert len(panel)==9
for r in range(6):
    if not r%2:orders={k:rng.sample(arms,len(arms)) for k in panel}
    for k in rng.sample(panel,len(panel)):
        for a in orders[k][::-1] if r%2 else orders[k]:
            run(a,k,r)
