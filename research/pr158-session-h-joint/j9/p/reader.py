"""Independent query-only extension. One long window and a separate untimed allocation count.
Same commands as the original query prelude. No change to the release executable.
"""
import json,os,struct,time,random,statistics as st,socket,subprocess as sp
from tempfile import TemporaryFile
from pathlib import Path
from memory_wire import connect,reply

def snap(pid):
    return time.clock_gettime_ns((-pid-1)*8+2)
def memory(pid):
    return {t[0][:-1]:int(t[1]) for t in map(str.split,Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines()) if t[0] in ('Pss:','Rss:')}
def sched(pid):
    return {f.parent.name:list(map(int,f.read_text().split())) for f in Path(f'/proc/{pid}/task').glob('*/schedstat')}
def run(arm,r,monitor):
    src='leaf' if arm=='self' else arm
    path=src+'/target-builtin/release/nazo-state-server'
    env=os.environ.copy()
    assert not {'LD_PRELOAD','H_PROFILE_FD'}&env.keys()
    with TemporaryFile() as f0:
        fd=f0.fileno()
        f0.truncate(4096)
        if monitor:env.update(H_PROFILE_FD=str(fd),LD_PRELOAD=str(Path('../sq6-q/libhru.so').resolve()))
        with sp.Popen([path,'127.0.0.1:0','128'],stdout=sp.PIPE,text=True,env=env,pass_fds=(fd,) if monitor else (),preexec_fn=lambda:os.sched_setaffinity(0,{32})) as p:
          try:
            addr=p.stdout.readline().strip()
            with connect(addr) as q:
                for i in range(40):assert q('SET',b'x%04d'%i,b'x%04d'%i)==b'+OK'
                for c in ('KEYS','DEL','EXISTS','MGET','GET','SADD','LLEN','STRLEN','TTL','PTTL',
                          'ZCARD','HGETALL','SCARD','INCR','GETDEL','TYPE','HKEYS','HVALS','SMEMBERS',
                          'PERSIST','HLEN','PFCOUNT','HEXISTS','SISMEMBER','LPUSH','LPOP','INCRBY'):
                    q(c,b'target:'+c.encode())
                wire=b'*2\r\n$4\r\nINFO\r\n$5\r\nSTATS\r\n'*16
                h,port=addr.split(':')
                with socket.create_connection((h,int(port)),timeout=10) as s, s.makefile('rb') as f:
                    s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
                    last=None
                    def once():
                        nonlocal last
                        s.sendall(wire)
                        for _ in range(16):
                            data=reply(f)
                            now=int(data.split(b'total_commands_processed:',1)[1].splitlines()[0])
                            assert last is None or now==last+1,(now,last)
                            last=now
                    for _ in range(64):once()
                    initial=last
                    n=256 if monitor else 4096
                    times=[];a=sched(p.pid);client=sched(os.getpid())
                    if monitor:os.pwrite(fd,bytes(4096),0)
                    before=snap(p.pid);start=time.monotonic_ns()
                    for _ in range(n):
                        t=time.monotonic_ns();once();times.append(time.monotonic_ns()-t)
                    wall=time.monotonic_ns()-start;cpu=snap(p.pid)-before
                    counts=struct.unpack('13Q',os.pread(fd,104,0))
                    b=sched(p.pid);end=sched(os.getpid())
                    assert last==initial+n*16 and int(bool(sum(counts)))==int(monitor)
                    row=dict(arm=arm,r=r,op='stats',n=1,p=16,size=0,work=n*16,initial=initial,final=last)
                    if monitor:row.update(events=counts)
                    else:
                        times.sort()
                        row.update(ns=wall,cpu_ns=cpu,qps=round(n*16e9/wall),cpu=round(cpu/(n*16),4),
                                   p50=st.median(times),p95=times[int(.95*n)],p99=times[int(.99*n)],p999=times[int(.999*n)],
                                   reader_wait_ns=sum(end[i][1]-client[i][1] for i in end.keys()&client.keys()),
                                   server_wait_ns=sum(b[i][1]-a[i][1] for i in b.keys()&a.keys()),churn=len(a.keys()^b.keys()),**memory(p.pid))
                    print(json.dumps(row),flush=True)
          finally:
            p.terminate();p.wait(timeout=5)
if __name__=='__main__':
    import sys
    os.sched_setaffinity(0,{40})
    if sys.argv[1]=='count':
        for a in ['leaf','self','pull']:run(a,0,True)
    elif sys.argv[1]=='timed':
        rng=random.Random(655105)
        for r in range(6):
            if r%2==0:order=rng.sample(['leaf','self','pull'],3)
            for a in order[::-1] if r%2 else order:run(a,r,False)
    else:raise ValueError(sys.argv)
