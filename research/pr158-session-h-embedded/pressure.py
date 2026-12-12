"""From tcp/. Replay default commands under a real, non-binding memory limit."""
import random
import sys
from run import run, panel

sys.path.insert(0, '..')
from memory_wire import connect

def enable(addr, ctx):
    with connect(addr) as send:
        assert send('CONFIG','SET','maxmemory',256*1024*1024,'maxmemory-policy','noeviction') == b'+OK'
        config = send('CONFIG','GET','maxmemory')
        assert config == [b'maxmemory', b'268435456'], config

if __name__ == '__main__':
    rng = random.Random(6551585)
    arms = ['head','aa','carry','ledger']
    for pair in range(3):
        order = {i:rng.sample(arms,len(arms)) for i in (0,1,3)}
        for lane in range(2):
            for i in rng.sample(list(order),len(order)):
                for a in order[i][::1 if not lane else -1]:
                    run(a,panel[i],2*pair+lane,setup=enable)
