from run import memory,snap
import os,sys,subprocess as sp,json,random,itertools
rng=random.Random(655)
arms=sys.argv[1].split(',')
for r in range(int(sys.argv[2])):
    for layer,op,n in rng.sample(list(itertools.product(['byte','native'],['get','set'],[1,4])),8):
        order=arms
        if os.getenv('PIN'):
            i=(r//2)%len(arms)
            order=arms[i:]+arms[:i]
        for arm in (order if r%2==0 else order[::-1]):
            with sp.Popen(['bin/native-'+arm,layer,op,str(n)],stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,set(range(32,32+n*2,2)))) as c:
                assert c.stdout.readline().strip()=='ready'
                if os.getenv('PIN'):
                    tids=sorted(set(map(int,os.listdir(f'/proc/{c.pid}/task')))-{c.pid})
                    assert len(tids)==n
                    for i,tid in enumerate(tids):os.sched_setaffinity(tid,{32+2*i})
                cpu=snap(c.pid)
                c.stdin.write('go\n');c.stdin.flush()
                elapsed=int(c.stdout.readline())
                cpu=snap(c.pid)-cpu
                mem=memory(c.pid)
                _,err=c.communicate('check\n',timeout=20)
                assert not c.returncode,err
                times=list(map(int,err.split()))
                assert len(times)==n
                work=n*2097152
                print(json.dumps(dict(arm=arm,layer=layer,r=r,n=n,op=op,work=work,ns=elapsed,qps=round(1e9*work/elapsed),cpu=round(cpu/work,2),pss=mem['Pss'],rss=mem['Rss'],p99max64=max(times))),flush=True)
