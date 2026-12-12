"""Pinned, matched public API test. A final alias arm 'aa' reuses the head ELF."""
import os, sys, json, subprocess as sp, time, random, itertools, signal
from pathlib import Path

C0=int(os.getenv('H_CORE',32))

def cpu(pid):
    return time.clock_gettime_ns((-pid-1)*8+2)

def gate(c):
    c.stdin.write('go\n')
    c.stdin.flush()

def run(arm, mode, cell, r, scale):
    layer, op, n, size, keys, iters = cell
    if scale < 0:
        iters = 10
    else:
        iters *= scale
    binary = Path('bin') / (('head' if arm=='aa' else arm)+'-'+mode)
    args = [str(binary),layer,op,str(n),str(size),str(keys),str(iters)]
    with sp.Popen(args,stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.PIPE,text=True,
                  preexec_fn=lambda:os.sched_setaffinity(0,{30} if os.getenv("H_INIT8") else set(range(C0,C0+2*n,2)))) as c:
        try:
            signal.alarm(60)
            assert c.stdout.readline().strip()=='pin'
            os.sched_setaffinity(c.pid,{30})
            proc=Path('/proc')/str(c.pid)
            tids=sorted(int(p.name) for p in (proc/'task').iterdir() if int(p.name)!=c.pid)
            assert len(tids)==n
            for i,tid in enumerate(tids):os.sched_setaffinity(tid,{C0+2*i})
            gate(c)
            assert c.stdout.readline().strip()=='ready'
            ticks=cpu(c.pid)
            gate(c)
            elapsed=int(c.stdout.readline())
            ticks=cpu(c.pid)-ticks
            mem={s.split(':')[0]:int(s.split()[1]) for s in (proc/'smaps_rollup').read_text().splitlines()
                 if s.startswith(('Rss:', 'Pss:', 'Pss_Anon:'))}
            _,err=c.communicate('finish\n',timeout=20)
            if c.returncode:raise RuntimeError(err[:500])
            qs=[list(map(int,s.split())) for s in err.splitlines()]
            assert len(qs)==n and all(len(q)==4 for q in qs)
            work=n*keys*iters
            return dict(arm=arm,mode=mode,r=r,layer=layer,op=op,n=n,size=size,keys=keys,
                        work=work,ns=elapsed,qps=round(1e9*work/elapsed),cpu_ns=ticks,
                        cpu=round(ticks/work,3),pss=mem['Pss'],rss=mem['Rss'],anon=mem.get('Pss_Anon'),
                        batch64=[max(q) for q in zip(*qs)])
        except BaseException:
            if c.poll() is None: c.kill()
            print(args,c.communicate()[1][:300],file=sys.stderr)
            raise
        finally:
            signal.alarm(0)

def timeout(*_):
    raise TimeoutError('worker failed to reach gate')

signal.signal(signal.SIGALRM,timeout)
core=[(l,op,n,64,256,4096 if op!='mix' else 4000)
      for l,op,n in itertools.product(('byte','native'),('set','get','mix'),(1,4))]
other=[(l,op,n,size,k,it) for l,op,size,k,it in [
    ('byte','resize',64,256,2048),('byte','ttl',64,256,2048),
    ('byte','take',64,256,1024),('native','take',64,256,1024),
    ('native','mget',64,256,512),('native','set',4096,256,512),
    ('byte','set',4096,256,512),('byte','set',64,8192,100),
    ('byte','get',64,8192,100),('native','mix',4096,256,500),
    ('byte','set',31,256,4096),('byte','set',81,256,4096)] for n in (1,4)]
panels={'core':core,'writes':[v for v in core if v[1]=='set'],
        'guard':[v for v in core if v[1]!='set'],'other':other,'all':core+other}
if __name__=='__main__':
    arms,modes,panel,rounds,scale=sys.argv[1:]
    arms=arms.split(',')
    rng=random.Random(158655)
    cells=list(itertools.product(modes.split(','),panels[panel]))
    for r in range(int(rounds)):
        for mode,cell in rng.sample(cells,len(cells)):
            i=(r//2)%len(arms)
            order=arms[i:]+arms[:i]
            for arm in (order if r%2==0 else order[::-1]):
                print(json.dumps(run(arm,mode,cell,r,int(scale)),separators=(',',':')),flush=True)
