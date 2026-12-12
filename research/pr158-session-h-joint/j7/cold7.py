"""Default server: no-state and many command first uses, count equivalence, selective readback.
Time is for the complete first command sweep from the client. Not a hot benchmark.
"""
from memory_wire import connect
from observe_wire import counts
from pathlib import Path
from contextlib import ExitStack
import json,sys,os,time,random,subprocess as sp,hashlib
def mem(pid):
    d={k:int(rest.strip().split()[0]) for k,rest in (line.split(':') for line in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines()[1:])}
    return [d[x] for x in ('Pss','Pss_Anon','Rss','Anonymous','Private_Dirty')]
def proc(pid):
    return time.clock_gettime_ns((-pid-1)*8+2)
cmds=[tuple(x.split()) for x in """GET x;GETDEL x;GETEX x;TYPE x;EXISTS x;DEL x;MGET x;STRLEN x;GETRANGE x 0 1;GETBIT x 0;BITCOUNT x;BITPOS x 1;TTL x;PTTL x;EXPIRETIME x;PEXPIRETIME x;PERSIST x;EXPIRE x 1;EXPIREAT x 1;PEXPIRE x 1;PEXPIREAT x 1;HGET x f;HKEYS x;HGETALL x;HVALS x;HLEN x;HSTRLEN x f;HMGET x f;HEXISTS x f;HDEL x f;SISMEMBER x f;SMEMBERS x;SCARD x;SREM x f;SUNION x;SDIFF x;SINTER x;SMISMEMBER x f;ZCARD x;ZCOUNT x 0 1;ZSCORE x f;ZRANGE x 0 -1;ZMSCORE x f;ZRANK x f;ZREVRANK x f;ZREM x f;LLEN x;LINDEX x 0;LRANGE x 0 1;LPOP x;RPOP x;XLEN x;XRANGE x - +;PFCOUNT x;OBJECT ENCODING x;MEMORY USAGE x;CLIENT ID;CONFIG GET maxmemory;TIME;ECHO test""".split(';')]
def run(a,n,r):
    arm='neat' if a=='self' else a
    with sp.Popen([arm+'/target-builtin/release/nazo-state-server','127.0.0.1:0','128'],stdout=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,{168,170,172,174})) as p:
        try:
            with ExitStack() as stack:
                addr=p.stdout.readline().strip()
                clients=[stack.enter_context(connect(addr)) for _ in range(n)]
                for q in clients:assert q('PING')==b'+PONG'
                before=mem(p.pid)
                start=proc(p.pid);begin=time.perf_counter_ns()
                for q in clients:
                    for cmd in cmds:
                        val=q(*cmd)
                        assert not (isinstance(val,bytes) and val.startswith(b'-')), (a,cmd,val)
                wall=time.perf_counter_ns()-begin;cpu=proc(p.pid)-start
                after=mem(p.pid)
                d=counts(q)
                assert len(d)==len(cmds)+1 and all(v==[n,0,0] for v in d.values()),d
                def check(args,want):
                    ans=q('latency','histogram',*args)
                    assert sorted(ans[::2])==sorted(want),(args,ans[::2])
                    for key,row in zip(ans[::2],ans[1::2]):
                        assert row[row.index(b'calls')+1]==n,(key,row)
                check((b'\xff',b'\x00','wrong'),[])
                check(('GET','GET','geT'),[b'get'])
                check(('CLIENT','CONFIG','OBJECT','MEMORY'),[b'client|id',b'config|get',b'object|encoding',b'memory|usage'])
                check(('ClIeNT|Id','GETDEL'),[b'client|id',b'getdel'])
                check(('CLI','GET|',b'GET\x00'),[])
                assert b'cmdstat_' not in q('INFO','memory')
                assert b'latency_percentiles_usec_get:' in q('INFO','latencystats')
                assert q('CONFIG','RESETSTAT')==b'+OK'
                check(('CLIENT','GET'),[])
                print(json.dumps(dict(arm=a,n=n,r=r,work=len(cmds)*n,before=before,after=after,
                    delta=[y-x for x,y in zip(before,after)],ns=wall,cpu_ns=cpu,
                    digest=hashlib.sha256(json.dumps(d,sort_keys=True).encode()).hexdigest())),flush=True)
        finally:
            p.terminate(); p.wait(timeout=8)
if __name__=='__main__':
    arms=sys.argv[1:]
    os.sched_setaffinity(0,{176,177,178,179})
    rng=random.Random(655107)
    for r in range(6 if len(arms)>1 else 1):
        for n in (1,8):
            if r%2==0:
                if n==1:order={}
                order[n]=rng.sample(arms,len(arms))
            for a in order[n] if not r%2 else order[n][::-1]:run(a,n,r)
