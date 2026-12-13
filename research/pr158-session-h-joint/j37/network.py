from run import panel,run
import random,sys
arms=['anchor','self','local','pr','base']
cells=panel[:7]+[('varset',16,16,64,80),('varmix',16,16,64,100)]+[(op+str(n),16,16,64,45 if n==4 else 14) for op in ('mixed','binary') for n in (4,16)]
if len(sys.argv)>1:
    assert sys.argv[1]=='smoke'
    for a in ('anchor','local','pr','base'):
        for op in ('mixed4','mixed16','binary4','binary16'):
            run(a,(op,16,2,64,1),0)
    sys.exit()
rng=random.Random(371013)
for r in range(6):
    if not r%2:order={c:rng.sample(arms,len(arms)) for c in cells}
    for c in rng.sample(cells,len(cells)):
        for a in order[c] if not r%2 else order[c][::-1]: run(a,c,r)
