"""Run the ordinary traffic and the two-phase protocol checks on one server at a time."""
import random,sys
from pathlib import Path
sys.path.insert(0,str(Path.cwd()))
from run import panel,run
from memory_wire import connect
def admit(addr,ctx):
    # Large enough for all 4096 records. This exercises enabled admission
    # without evicting a key from the equality oracle.
    with connect(addr) as q:
        assert q('CONFIG','SET','maxmemory-policy','noeviction','maxmemory',1<<28)==b'+OK'
        assert b'maxmemory:268435456' in q('INFO','memory')
rng=random.Random(15820261304)
ordinary=panel[:5]+[panel[6],panel[5]]
cells=ordinary+[(op,16,16,64,n) for op,n in [('varset',80),('varmix',100),('limitset',80)]]
if len(sys.argv)>1:
    assert sys.argv[1]=='smoke'
    for arm in ('local','anchor','base'):
        for verb in ('varset','varmix'):run(arm,(verb,16,2,64,1),0)
        if arm!='base':run(arm,('limitset',16,2,64,1),0,setup=admit)
    sys.exit()
for r in range(6):
    if r%2==0:
        orders={c:rng.sample(['anchor','self','local']+(['base'] if c[0]!='limitset' else []),3 if c[0]=='limitset' else 4) for c in cells}
    for cell in rng.sample(cells,len(cells)):
        arms=orders[cell]
        for arm in arms[::-1] if r%2 else arms:
            run(arm,cell,r,setup=admit if cell[0]=='limitset' else None)
