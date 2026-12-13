"""Read every response and immediately compare command attribution with the original PR."""
from memory_wire import connect
from observe_wire import counts
import json,subprocess as sp,sys,hashlib
def run(arm):
    target='tcp/bin/'+arm
    with sp.Popen([target,'127.0.0.1:0','128'],stdout=sp.PIPE,text=True) as proc:
        try:
            with connect(proc.stdout.readline().strip()) as q:
                key=b'tag\0name'
                assert q('SET',key,b'abc')==b'+OK'
                script=[
                    ('GET',key),('GeT',key),('GET',),('GET',key),
                    (b'GET\0',key),(b'GET\xff',key),('PTTL',key),('PttL',key),
                    ('GETEX',key),('GETEX',key,'WRONG'),('SET',key,b'abc'),('SET',key,b'abc','NX'),
                    ('CLIENT','GETNAME'),('CLIENT','ID'),('CLIENT','unknown'),('CLIENT',),('CLIENT','GETNAME'),
                    ('CONFIG','GET','latency-tracking'),('CONFIG','GET','missing-h-158'),('CONFIG','x'),
                    ('OBJECT','ENCODING',key),('OBJECT','ENCODING',key),('OBJECT','invalid',key),
                    ('MULTI',),('GET',key),('gEt',key),('INCR',key),('EXEC',),
                    ('MULTI',),('GET',),('EXEC',),('MULTI',),('STRLEN',key),('DISCARD',),
                    ('EVAL',"return redis.call('get',KEYS[1])",1,key),
                    ('EVAL',"local z=redis.pcall('incr',KEYS[1]);return z",1,key),
                    ('EVAL',"return redis.call('get',KEYS[1])",1,key),
                    ('MEMORY','USAGE',key),('MEMORY','missing'),('MEMORY','USAGE',key),
                    ('GET',key),('GET',key),('PING',),('GET',key)]
                observations=[]
                for _ in range(2):
                    assert q('CONFIG','RESETSTAT')==b'+OK'
                    answers=[q(*a) for a in script]
                    summary=counts(q)
                    assert answers[0:2]==[b'abc']*2 and answers[2].startswith(b'-ERR')
                    assert answers[4].startswith(b'-ERR') and answers[5].startswith(b'-ERR')
                    assert answers[-1]==b'abc' and answers[-2]==b'+PONG'
                    assert summary['get'][0]>=6 and summary['get'][1]>=1 and summary['incr'][2]>=1
                    assert summary['client|getname'][0]==2
                    assert summary['object|encoding'][0]==2
                    assert summary['memory|usage'][0]==2
                    assert summary['eval'][0]==3
                    observations.append([answers,summary])
                assert observations[0]==observations[1]
                return observations[0]
        finally:
            proc.terminate()
            proc.wait(5)
base=run('anchor')
for arm in ['anchor']+sys.argv[1:]:
    result=base if arm=='anchor' else run(arm)
    assert base==result,(arm,[(a,b) for a,b in zip(base[0],result[0]) if a!=b],base[1],result[1])
    digest=hashlib.sha256(repr((result[0],sorted(result[1].items()))).encode()).hexdigest()
    print(json.dumps(dict(arm=arm,epochs=2,requests=len(result[0]),digest=digest,counters=result[1]),separators=(',',':')),flush=True)
