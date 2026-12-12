"""Three independently shuffled blocks and their exact reverses. Same work per cell."""
from run import run,panel
import random,sys
rng=random.Random(202612120655)
arms=sys.argv[1].split(',')
scale=int(sys.argv[2])
indexes=[int(i) for i in sys.argv[3]]
for pair in range(3):
    orders={i:rng.sample(arms,len(arms)) for i in indexes}
    for lane in (0,1):
        for i in rng.sample(indexes,len(indexes)):
            order=orders[i]
            for arm in (order[::-1] if lane else order):
                run(arm,panel[i],2*pair+lane,scale=scale)
