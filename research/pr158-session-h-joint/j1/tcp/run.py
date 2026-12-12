"""Run in a clean directory with main/, pr/ and immutable server binaries under bin/."""
import os, sys, time, json, subprocess as sp, random, hashlib, pathlib, contextlib
P=pathlib.Path
def snap(pid):
    return time.clock_gettime_ns((-pid-1)*8+2)
def memory(pid):
    return {s.split(':')[0]:int(s.split()[1]) for s in P(f'/proc/{pid}/smaps_rollup').read_text().splitlines() if s.startswith(('Rss:', 'Pss:', 'Pss_Anon:', 'Pss_File:'))}
def sched():
    return [int(s.split()[8]) for s in open('/proc/stat') if s.split()[0] in ('cpu168','cpu170','cpu172','cpu174')]
def run(arm,cell,r,profile=False,scale=1,setup=None):
    op,p,n,size,blocks=cell
    count=blocks*(2560//p)*scale
    work=n*p*count
    tag=f'{arm}-{op}-{p}-{n}-{size}-{r}'
    with contextlib.ExitStack() as ctx:
        env=os.environ.copy()
        fds=()
        if profile:
            fd=ctx.enter_context(open(tag+'.pc','wb')).fileno()
            fds=(fd,)
            env.update(LD_PRELOAD=str(P('libsample.so').resolve()), H_PROFILE_FD=str(fd))
        s=sp.Popen(['bin/'+arm,'127.0.0.1:0','128'],env=env,pass_fds=fds,stdout=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,{168,170,172,174}))
        try:
            addr=s.stdout.readline().strip()
            assert addr.startswith('127.0.0.1:'),addr
            if setup:setup(addr,ctx)
            if profile:P(tag+'.maps').write_text(P(f'/proc/{s.pid}/maps').read_text())
            c=sp.Popen(['./client',addr,op,str(p),str(n),str(count),str(size)],stdin=sp.PIPE,stdout=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,set(range(176,192))))
            try:
                assert c.stdout.readline().strip()=='ready'
                before=memory(s.pid)
                if profile:os.ftruncate(fd,0);os.lseek(fd,0,0)
                st=sched()
                cc=snap(c.pid)
                cpu=snap(s.pid)
                c.stdin.write('go\n');c.stdin.flush()
                elapsed=int(c.stdout.readline())
                cpu=snap(s.pid)-cpu
                cc=snap(c.pid)-cc
                steal=sum(sched())-sum(st)
                end=memory(s.pid)
                line=c.communicate('check\n',timeout=20)[0]
                assert c.returncode==0 and s.poll() is None
                q=list(map(int,line.split()))
                assert len(q)==4
                print(json.dumps(dict(arm=arm,r=r,op=op,p=p,n=n,size=size,work=work,ns=elapsed,qps=round(1e9*work/elapsed),cpu=round(cpu/work,2),cli=round(cc/work,2),cores=round(cpu/elapsed,3),p50=q[0],p95=q[1],p99=q[2],p999=q[3],pss=end['Pss'],anon=end.get('Pss_Anon'),file=end.get('Pss_File'),rss=end['Rss'],warm_pss=before['Pss'],steal_ticks=steal)),flush=True)
            finally:
                if c.poll() is None:c.kill();c.wait()
        finally:
            if s.poll() is None:s.terminate()
            s.wait(timeout=5)
panel=[('get',16,16,64,120),('set',16,16,64,80),('mget',16,16,64,45),('mix',16,16,64,100),('get',64,16,4096,10),('get',1,1,64,6),('ping',16,16,64,120),('miss',16,16,64,120)]
if __name__=='__main__':
    mode,arms,rounds,which,scale=sys.argv[1:]
    rng=random.Random(158655)
    order=arms.split(',')
    for r in range(int(rounds)):
        for cell in rng.sample([panel[int(i)] for i in which],len(which)):
            for arm in (order if r%2==0 else order[::-1]):
                run(arm,cell,r,mode=='profile',int(scale))
