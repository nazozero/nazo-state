"""Default server, ordinary protocol, immediate visibility after ACK. No timing here."""
from memory_wire import connect,reply
import concurrent.futures as cf
from pathlib import Path
import json,socket,subprocess,sys,threading

def counts(q):
    info=q("INFO","COMMANDSTATS")
    assert isinstance(info,bytes),info
    result={}
    for line in info.splitlines():
        if not line.startswith(b'cmdstat_'):continue
        key,parts=line[8:].split(b':',1)
        fields=dict(kv.split(b'=',1) for kv in parts.split(b','))
        result[key.decode()]=[int(fields[f]) for f in (b'calls',b'rejected_calls',b'failed_calls')]
    return result
def stage(addr, x, n):
    host,port=addr.split(':')
    with socket.create_connection((host,int(port)),timeout=15) as s,s.makefile('rb') as f:
        k=b'x%04d'%x
        wire=(b'*2\r\n$3\r\nGET\r\n$5\r\n'+k+b'\r\n')
        s.sendall(wire*n)
        assert all(reply(f)==k for _ in range(n))
    return n
def check(arm):
    b=arm+'/target-builtin/release/nazo-state-server'
    with subprocess.Popen([b,'127.0.0.1:0','128'],stdout=subprocess.PIPE,text=True) as proc:
        try:
            addr=proc.stdout.readline().strip()
            with connect(addr) as q:
                good=lambda v:v==b'+OK'
                def cfg(*a):
                    answer=q("CONFIG","SET",*a)
                    assert good(answer),answer
                def reset():
                    assert good(q("CONFIG","RESETSTAT"))
                for i in range(24):assert good(q("SET",b'x%04d'%i,b'x%04d'%i))
                reset()
                with cf.ThreadPoolExecutor(24) as pool:
                    for count in [643,17,477]:
                        done=sum(pool.map(lambda x:stage(addr,x,count),range(24)))
                        result=counts(q)
                        assert result['get']==[done,0,0],result
                        h=q('LATENCY','HISTOGRAM','GET')
                        assert b'calls' in h[1] and done==h[1][h[1].index(b'calls')+1],h
                        reset()
                        assert 'get' not in counts(q)
                cfg('slowlog-log-slower-than',0,'slowlog-max-len',17,'slowlog-entry-max-argc',4,'slowlog-entry-max-string-len',5)
                assert good(q('CLIENT','SETNAME','observe-test'))
                assert good(q('SLOWLOG','RESET'))
                key=b'a\x00b\xffc'
                val=b'\x00\xff\r\n\xaa\xcc\xdd'
                assert good(q('SET',key,val))
                assert q('GET',key)==val
                assert q('MGET',key,b'0',b'1',b'2',b'3',b'4')==[val]+[None]*5
                assert good(q('SET',b'',b''))
                cfg('slowlog-log-slower-than',-1,'slowlog-entry-max-argc',32,'slowlog-entry-max-string-len',128)
                logs=q('SLOWLOG','GET',-1)
                assert q('SLOWLOG','LEN')==len(logs)
                expect=[([b'SET',key,val[:5]+b'... (2 more bytes)'],3),([b'GET',key],2),
                        ([b'MGET',key,b'0',b'... (4 more arguments)'],7),([b'SET',b'',b''],3)]
                assert [(e[3],e[6]) for e in reversed(logs) if e[3][0] in (b'SET',b'GET',b'MGET')]==expect,logs
                for e in logs:
                    assert len(e)==8 and e[4].startswith(b'127.0.0.1:') and e[5]==b'observe-test' and 0<=e[7]<=e[2],e
                cfg('slowlog-max-len',2)
                assert q('SLOWLOG','LEN')==2
                cfg('slowlog-log-slower-than',0,'slowlog-max-len',0)
                assert q('GET',key)==val and q('SLOWLOG','LEN')==0
                cfg('slowlog-log-slower-than',-1,'slowlog-max-len',128)
                reset()
                assert good(q('MULTI')) and q('GET',key)==b'+QUEUED'
                assert q('SET',key,b'v')==b'+QUEUED' and q('EXEC')==[val,b'+OK']
                assert q('EVAL',"return redis.call('GET',KEYS[1])",1,key)==b'v'
                assert q('GET').startswith(b'-ERR')
                assert q('INCR',key).startswith(b'-ERR')
                final=counts(q)
                wanted={'get':[2,1,0],'set':[1,0,0],'eval':[1,0,0],'exec':[1,0,0],'incr':[1,0,1]}
                for k,v in wanted.items(): assert final.get(k)==v,final
                print(json.dumps(dict(arm=arm,reads=[24*n for n in (643,17,477)],counts_histogram_reset=True,
                    slowlog_binary_limits=True,no_stale_args=True,commands={k:final[k] for k in wanted})),flush=True)
        finally:
            proc.terminate()
            proc.wait(5)
if __name__=='__main__':
    for a in sys.argv[1:]:check(a)
