"""Public Native with A's exact driver and timers. Also retain the J8 memory readers."""
from pathlib import Path
import json,os,random,sys,signal,subprocess as sp
from window import window,timeout
from j8.s8 import observe
cpu0=int(sys.argv[1])
mode=sys.argv[2]
cpus=list(range(cpu0,cpu0+8,2))
observer=[cpu0+1,cpu0+3]
assert cpu0 in (144,168)
assert set(cpus+observer)<=os.sched_getaffinity(0)
os.sched_setaffinity(0,{cpu0-1})
if mode=='plan':
    rng=random.Random(15820261228)
    arms=['anchor','local','base','self']
    cells=[dict(surface='native',op=op,n=n,size=64,batches=262144)
        for n in (4,1) for op in (('varset','get','set','mix','mget') if n==4 else ('varset','get','set'))]
    for r in range(6):
        if not r%2:orders={str(c):rng.sample(arms,len(arms)) for c in cells}
        for cell in rng.sample(cells,len(cells)):
            labels=orders[str(cell)]
            for arm in labels if not r%2 else labels[::-1]:
                print(json.dumps(dict(arm=arm,r=r,cell=cell,phase='native'),separators=(',',':')))
elif mode=='native':
    signal.signal(signal.SIGALRM,timeout)
    root=Path('bin').resolve()
    out=Path('errors')
    out.mkdir()
    plan={'embedded_cpus':cpus}
    for i,row in enumerate(map(json.loads,open("out/plan.txt"))):
        signal.alarm(55)
        try:t=window(root,out,plan,row,i)
        finally:signal.alarm(0)
        assert t['complete'] and t['cpu_ns']>0 and t['work']==row['cell']['n']*16*row['cell']['batches']
        d=t.pop("cell")
        t.update(d,ns=t['elapsed_ns'],cpu=t['cpu_ns_per_op'],p=16,keys=d['n']*64,
                 Pss=t['memory_kib']['Pss'],Rss=t['memory_kib']['Rss'],anon=t['memory_kib']['Pss_Anon'])
        for k in ('p50','p95','p99','p999'):t[k]=t.pop(k+'_ns')
        print(json.dumps(t,separators=(',',':')),flush=True)
elif mode=='watch':
    for a,r,c in observe(['anchor','self','local']):
        if c[0]>4:continue
        group=','.join(map(str,cpus+observer))
        args=['taskset','-c',group,'bin/w8-'+a,a,str(r),*map(str,c)]
        sp.run(args,check=True,timeout=60)
else:raise ValueError(mode)
