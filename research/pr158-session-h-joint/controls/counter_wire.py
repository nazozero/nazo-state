"""Count all ACKed commands across modes, workers, nested errors and independent servers.
reader mode measures account extraction, including any extra aggregation at INFO."""
import concurrent.futures as cf, threading,sys,subprocess as sp,os,time,socket,json,statistics as st,random
from pathlib import Path
from memory_wire import connect,reply
from observe_wire import counts,stage

def total(q):
    z=q('LATENCY','HISTOGRAM','GET')
    return 0 if not z else z[1][z[1].index(b'calls')+1]
def cfg(q,flag):
    assert q('CONFIG','SET','latency-tracking',('yes' if flag else 'no'))==b'+OK'
def snap(pid):
    return time.clock_gettime_ns((-pid-1)*8+2)
def run(arm,mode,r=0):
    src='hbase' if arm=='self' else arm
    path=src+'/target-builtin/release/nazo-state-server'
    with sp.Popen([path,'127.0.0.1:0','128'],stdout=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,{168,170,172,174})) as p:
      try:
        addr=p.stdout.readline().strip()
        with connect(addr) as q:
            for i in range(40):assert q('SET',b'x%04d'%i,b'x%04d'%i)==b'+OK'
            if mode=='check':
                with cf.ThreadPoolExecutor(40) as pool:
                    windows=[]
                    for s in range(3):
                        assert q('CONFIG','RESETSTAT')==b'+OK'
                        assert 'get' not in counts(q) and total(q)==0
                        done=sampled=0
                        for k,flag in enumerate((True,False,True,False)):
                            cfg(q,flag)
                            n=sum(pool.map(lambda x:stage(addr,x,173+k*17),range(40)))
                            done+=n;sampled+=n if flag else 0
                            assert counts(q)['get']==[done,0,0] and total(q)==sampled
                        # The instantaneous order with CONFIG is intentionally unconstrained.
                        stop=threading.Event()
                        first=threading.Event()
                        def toggle():
                            with connect(addr) as t:
                                i=0
                                while not stop.is_set():
                                    cfg(t,i%2==0);first.set();i+=1
                            return i
                        future=pool.submit(toggle)
                        assert first.wait(10)
                        try:n=sum(pool.map(lambda x:stage(addr,x,1289),range(39)))
                        finally:stop.set()
                        k=future.result(timeout=10)
                        got=total(q);done+=n
                        assert sampled<=got<=sampled+n
                        cfg(q,False)
                        assert q('GET').startswith(b'-ERR')
                        assert q('GET',b'absent') is None
                        assert counts(q)['get']==[done+1,1,0] and total(q)==got
                        windows.append([done+1,sampled,n,got,k])
                    print(json.dumps(dict(arm=arm,windows=windows)),flush=True)
            elif mode=='read':
                # Exercise many independent commands, without excessive reply volume.
                for c in ('KEYS','DEL','EXISTS','MGET','GET','SADD','LLEN','STRLEN','TTL','PTTL',
                          'ZCARD','HGETALL','SCARD','INCR','GETDEL','TYPE','HKEYS','HVALS','SMEMBERS',
                          'PERSIST','HLEN','PFCOUNT','HEXISTS','SISMEMBER','LPUSH','LPOP','INCRBY'):
                    q(c,b'target:'+c.encode())
                for op,cmd in [('stats',('INFO','STATS')),('commands',('INFO','COMMANDSTATS')),('hist',('LATENCY','HISTOGRAM','GET'))]:
                    blob=[x.encode() for x in cmd]
                    wire=(b'*%d\r\n'%len(cmd)+b''.join(b'$%d\r\n%s\r\n'%(len(v),v) for v in blob))*16
                    h,port=addr.split(':')
                    with socket.create_connection((h,int(port)),timeout=10) as s, s.makefile('rb') as f:
                        s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
                        def once():
                            s.sendall(wire)
                            for _ in range(16):
                                msg=reply(f)
                                if op=='hist':assert msg[0]==b'get'
                                else:assert isinstance(msg,bytes) and (b'total_commands_processed:' if op=='stats' else b'cmdstat_get:') in msg
                        for _ in range(12):once()
                        times=[];before=snap(p.pid);start=time.monotonic_ns()
                        for _ in range(256):
                            t=time.monotonic_ns();once();times.append(time.monotonic_ns()-t)
                        wall=time.monotonic_ns()-start;cpu=snap(p.pid)-before
                        print(json.dumps(dict(arm=arm,r=r,op=op,n=1,p=16,size=0,work=4096,ns=wall,qps=round(4096e9/wall),
                            cpu=round(cpu/4096,3),p50=st.median(times),p99=sorted(times)[253])),flush=True)
            else:raise ValueError(mode)
      finally:p.terminate();p.wait(timeout=5)
if __name__=='__main__':
    mode,*arms=sys.argv[1:]
    os.sched_setaffinity(0,{176,177,178,179})
    rng=random.Random(655105)
    for r in range(6 if mode=='read' else 1):
        if r%2==0:order=rng.sample(arms,len(arms))
        for a in order[::-1] if r%2 else order:run(a,mode,r)
