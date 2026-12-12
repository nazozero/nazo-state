"""Native accounting. All comparisons use the original driver and independent keys."""
import random,json,sys,os,subprocess as sp
def plan(arms):
    rng=random.Random(1586558)
    cells=[('byte',op,n,64,256,it) for op,it in [('resize',3840),('set',6144),('take',1024),('get',6144),('mix',6000)] for n in (1,4)]
    cells+=[('native',op,n,64,256,it) for op,it in [('set',6144),('take',1024)] for n in (1,4)]
    cells+=[('byte',op,n,z,256,it) for op,z,it in [('take',31,1024),('take',4096,384),('set',4096,768),('ttl',64,2048)] for n in (1,4)]
    cells+=[('byte',op,n,64,256,it) for op,it in [('resize',2048),('take',512)] for n in (8,12)]
    for r in range(6):
        if not r%2:orders={c:rng.sample(arms,len(arms)) for c in cells}
        for c in rng.sample(cells,len(cells)):
            for a in orders[c] if not r%2 else orders[c][::-1]:yield a,r,c
def observe(arms):
    rng=random.Random(1586568)
    # No modification after a single owner / hand-off. Then one/four writing
    # workers against zero, infrequent, or continuously polling readers.
    cases=[(0,0,0,262144),(0,0,1,262144)]
    cases+=[(w,n,us,131072) for w in (1,4) for n,us in ((0,0),(1,1000),(1,0),(2,0))]
    cases+=[(12,2,0,32768)]
    for r in range(6):
        if not r%2:orders={c:rng.sample(arms,len(arms)) for c in cases}
        for c in rng.sample(cases,len(cases)):
            for a in orders[c] if not r%2 else orders[c][::-1]: yield a,r,c
if __name__=='__main__':
    assert os.getenv('H_INIT8')=='1' and os.getenv('H_CORE')=='168'
    if sys.argv[1]=='watch':
        for a,r,c in observe(sys.argv[2].split(',')):
            group=','.join(str(168+i*2) for i in range(min(c[0]+c[1]+1,12)))
            if c[0]+c[1]>12:group+=',60,62'
            args=['taskset','-c',group,'bin/w8-'+a,a,str(r),*map(str,c)]
            child=sp.run(args,capture_output=True,timeout=50,text=True)
            print(child.stdout,end='',flush=True)
            if child.returncode:raise RuntimeError((args,child.stderr[:1500]))
    else:
        from run import run
        for a,r,c in plan(sys.argv[2].split(',')):
            print(json.dumps(run(a,'direct',c,r,1),separators=(',',':')),flush=True)
