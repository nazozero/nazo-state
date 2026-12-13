"""Completion-driven observation of changing keys. CPU includes observer cost, including the last immediate query."""
import json,random,sys,os,time,subprocess as sp
from pathlib import Path
seed=1584402
c=int(sys.argv[1])
assert c in (168,144)
assert set(range(c-1,c+7))<=os.sched_getaffinity(0)
os.sched_setaffinity(0,{c-1})
available={c,c+1,c+2,c+3,c+4,c+6}
rng=random.Random(seed)
def pss(pid):
    return {k:int(x.split()[0]) for k,x in (line.split(':',1) for line in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines()) if k in ('Pss','Rss','Pss_Anon')}
def cpu(pid):return time.clock_gettime_ns((-pid-1)*8+2)
def trial(arm,r,workers,readers,pause):
    ops=262144
    cmd=['bin/motion-'+arm,*map(str,(workers,readers,pause,ops))]
    with sp.Popen(cmd,preexec_fn=lambda:os.sched_setaffinity(0,available),stdin=sp.PIPE,stdout=sp.PIPE,text=True) as t:
        try:
            assert t.stdout.readline().strip()=='ready'
            before=pss(t.pid)
            begin=cpu(t.pid)
            t.stdin.write('go\n');t.stdin.flush()
            ns=int(t.stdout.readline().strip())
            ticks=cpu(t.pid)-begin
            after=pss(t.pid)
            line,_=t.communicate('verify\n',timeout=20)
            assert t.returncode==0
            d=json.loads(line)
        finally:
            if t.poll() is None:t.kill()
    assert (d['first_keys'],d['first_bytes'])==(workers,workers*40)
    assert (d['samples']>0)==(readers>0)
    assert all(d[k]<=d['samples'] for k in ('bad_keys','bad_bytes','mismatch'))
    if arm!='local':
        assert d['bad_keys']==d['bad_bytes']==0
    n=workers*ops
    p50,p95,p99,p999=d['latency']
    assert 0<p50<=p95<=p99<=p999
    result=dict(surface='moves',op='handoff',r=r,arm=arm,n=workers,p=16,size=readers,keys=workers,threshold=pause,work=n,ns=ns,ticks=ticks,cpu=ticks/n,qps=1e9*n/ns,p50=p50,p95=p95,p99=p99,p999=p999,anon=after['Pss_Anon'],pss=after['Pss'],rss=after['Rss'],before=before,**d)
    print(json.dumps(result,separators=(',',':')),flush=True)
if __name__=='__main__':
    cells=[(w,n,us) for w in (1,4) for n,us in ((0,0),(1,1000),(1,0),(2,0))]
    arms=['anchor','self','local']
    for r in range(6):
        if not r%2:orders={c:rng.sample(arms,len(arms)) for c in cells}
        for case in rng.sample(cells,len(cells)):
            for arm in orders[case] if not r%2 else reversed(orders[case]):
                trial(arm,r,*case)
