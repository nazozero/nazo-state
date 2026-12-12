"""Predefined balanced order for isolated arms, same-ELF null control and confirmation."""
import sys,random
from run import run,panel
arms=sys.argv[1].split(',')
which=sys.argv[2]
rng=random.Random(655158)
cells = dict(leaves=panel[:4], aa=panel, final=panel, width=[(op,16,n,64,200) for op in ('get','set','mix') for n in (1,4)])
for r in range(6):
    if len(arms)==3:
        i=r//2
    elif len(arms)==6:
        i=r
    else:
        i=0
    order=arms[i:]+arms[:i]
    if len(arms)!=6 and r%2:
        order.reverse()
    for cell in rng.sample(cells[which],len(cells[which])):
        for arm in order:
            run(arm,cell,r,scale=2 if which=='final' else 1)
