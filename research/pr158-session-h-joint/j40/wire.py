from pathlib import Path
import sys, random
sys.path.insert(0,str(Path.cwd()))
from run import panel,run
from memory_wire import connect
def admit(addr,ctx):
    with connect(addr) as q:
        assert q('CONFIG','SET','maxmemory-policy','noeviction','maxmemory',1<<28)==b'+OK'
        assert b'maxmemory:268435456' in q('INFO','memory')
arms=['anchor','self','local','pr']
cells=panel[:5]+[panel[6]]+[(op,16,16,64,n) for op,n in [('varset',80),('varmix',100),('limitset',80)]]
cells+=[(op,16,16,4096,10) for op in ('set','varset','varmix','limitset')]
if len(sys.argv)>1:
    assert sys.argv[1]=='smoke'
    for arm in arms:
        for verb in ('set','varset','varmix','limitset'):
            run(arm,(verb,16,2,4096,1),0,setup=admit if verb=='limitset' else None)
    sys.exit()
rng=random.Random(401613)
for r in range(6):
    if not r%2:orders={c:rng.sample(arms,len(arms)) for c in cells}
    for c in rng.sample(cells,len(cells)):
        for arm in orders[c] if not r%2 else orders[c][::-1]:
            run(arm,c,r,setup=admit if c[0]=='limitset' else None)
