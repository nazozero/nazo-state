"""Closed public connection pairs, one ByteStore & runtime per process. All clients checked."""
import json, os, sys, subprocess as sp, random, time, signal, struct, tempfile
from pathlib import Path
def rss(pid):
    return {s.split(':')[0]:int(s.split()[1]) for s in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines()
        if s.startswith(('Pss:','Rss:','Pss_Anon:'))}
def snap(pid):return time.clock_gettime_ns((-pid-1)*8+2)
def call(arm,r,surface,op,n,size,batches,diag=False):
    opt={'cpuOff':'off-cpu-tracking=no','histOff':'latency-tracking=no','defaultOn':'off-cpu-tracking=yes'}
    binary='composed' if arm in (*opt,'self') else arm
    copt=opt.get(arm,'default')
    b='bin/sessions-'+binary+'-builtin'
    work=n*batches*16
    env=os.environ.copy()
    with tempfile.TemporaryFile() as f:
        if diag:
            f.truncate(4096)
            env.update(LD_PRELOAD=str(Path('j1/libhru.so').resolve()),H_PROFILE_FD=str(f.fileno()))
        with sp.Popen([b,surface,op,copt,str(n),str(size),str(batches)],env=env,pass_fds=[f.fileno()] if diag else [],
                preexec_fn=lambda:os.sched_setaffinity(0,{176}),stdin=sp.PIPE,stdout=sp.PIPE,stderr=sp.PIPE,text=True) as c:
            try:
                assert c.stdout.readline().strip()=='ready'
                before=rss(c.pid)
                if diag:os.pwrite(f.fileno(),bytes(4096),0)
                start=snap(c.pid)
                c.stdin.write('go\n');c.stdin.flush()
                ns=int(c.stdout.readline())
                ticks=snap(c.pid)-start
                events=struct.unpack('10Q',os.pread(f.fileno(),80,0)) if diag else ()
                end=rss(c.pid)
                line,err=c.communicate('verify\n',timeout=15)
                assert c.returncode==0,err[:360]
                p50,p95,p99,p999,wait,slices=map(int,line.split())
                assert 0<p50<=p95<=p99<=p999
                print(json.dumps(dict(arm=arm,r=r,surface=surface,op=op,n=n,size=size,batches=batches,work=work,
                      ns=ns,qps=round(work*1e9/ns),cpu_ns=ticks,cpu=round(ticks/work,3),cores=round(ticks/ns,4),
                      pss=end['Pss'],anon=end['Pss_Anon'],rss=end['Rss'],warm=before['Pss'],
                      p50=p50,p95=p95,p99=p99,p999=p999,runqueue_ns=wait,timeslices=slices,
                      **({'events':events} if diag else {})),separators=(',',':')),flush=True)
            except BaseException:
                if c.poll() is None:c.kill()
                print(b,op,r,c.communicate()[1][:400],file=sys.stderr)
                raise
def cap(_sig,_frame):
    raise TimeoutError('driver did not finish')
if __name__=='__main__':
    signal.signal(signal.SIGALRM,cap)
    panel,names,rounds=sys.argv[1:]
    arms=names.split(',')
    groups={
     'mini':[(s,o,n,64,512) for s in ('request','commands') for o in ('get','set','mixed20') for n in (1,4)],
     'counters':[(s,o,1,64,4096) for s in ('request','commands') for o in ('get','set','mixed20')]+[('commands','set',1,size,1024) for size in (4096,16384)],
     'cpu':[(s,o,n,64,32768) for s in ('request',) for o in ('get','set') for n in (1,4)],
     'short':[(s,o,n,64,32768) for s in ('request','commands') for o in ('get','set','mixed20') for n in (1,4)],
     'large':[('commands','set',n,size,it) for size,it in ((4096,12288),(16384,4096)) for n in (1,4)]+
             [('request','get',n,4096,12288) for n in (1,4)]
    }
    cases=groups[panel]
    rng=random.Random(158164655)
    for r in range(int(rounds)):
        if not r%2:orders={k:rng.sample(arms,len(arms)) for k in cases}
        for k in rng.sample(cases,len(cases)):
            for a in orders[k][::-1] if r%2 else orders[k]:
                signal.alarm(55)
                call(a,r,*k,diag=panel=='counters')
                signal.alarm(0)
