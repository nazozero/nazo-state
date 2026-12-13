"""Same-executable diagnostic ladder. Output retains exact randomized schedules for existing validators."""
import sys,os,json,io,contextlib,random,signal
from pathlib import Path
from run import run,panel
from session_panel import call,cap
from panel import plan

arms="all,dup,noCPU,noHist,noStats,noProbe,noScope,flag".split(',')
def cases(mode):
    if mode=='short':
        yield from plan('short',arms)
    elif mode=='service':
        rng=random.Random(202612120655)
        ids=list(range(8))
        for pair in range(3):
            orders={i:rng.sample(arms,len(arms)) for i in ids}
            for lane in (0,1):
                for i in rng.sample(ids,len(ids)):
                    order=orders[i]
                    for name in (order[::-1] if lane else order):
                        yield (name,2*pair+lane,*panel[i])
    else:
        raise ValueError(mode)

def one(mode):
    signal.signal(signal.SIGALRM,cap)
    home=Path.cwd()
    if mode=='service':os.chdir('tcp')
    try:
        for name,r,*cell in cases(mode):
            os.environ['H158_OBS']=name
            signal.alarm(55)
            out=io.StringIO()
            with contextlib.redirect_stdout(out):
                if mode=='service':run('meter',tuple(cell),r)
                else:call('meter',r,*cell)
            signal.alarm(0)
            row=json.loads(out.getvalue())
            assert row['arm']=='meter' and row['r']==r
            row['arm']=name
            print(json.dumps(row,separators=(',',':')),flush=True)
    finally:os.chdir(home)
if __name__=='__main__':
    one(sys.argv[1])
