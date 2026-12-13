from pathlib import Path
import json,subprocess as sp,sys
sys.path.insert(0,str(Path('../joint33').resolve()))
from memory_wire import connect
fields=Path('fields.txt').read_text().split()
with sp.Popen(['meter/target-count/debug/nazo-state-server','127.0.0.1:0','128'],stdout=sp.PIPE,stderr=sp.PIPE,text=True) as s:
    try:
        with connect(s.stdout.readline().strip()) as call:
            def count():
                assert b'used_memory_dataset' in call('INFO','memory')
                line=s.stderr.readline()
                assert line.startswith('H39 '),line
                return json.loads(line[4:])
            key=b'owner-key'
            v=b'v'*64
            assert call('SET',key,v)==b'+OK'
            count();fee=count()
            assert count()==fee
            for name,args,result in [('get',('GET',key),v),('ping',('PING',),b'+PONG'),('set',('SET',key,v),b'+OK'),('miss',('GET','miss'),None),('mget',('MGET',key,key,key,key),[v]*4),('exists',('EXISTS',key),1),('ttl',('PTTL',key),-1)]:
                for n in [1,2,8,256]:
                    count()
                    for _ in range(n):
                        reply=call(*args)
                        assert reply==result,(name,type(reply),str(reply)[:45])
                    row=[a-b for a,b in zip(count(),fee,strict=True)]
                    if n==1:first=row
                    elif n==2:step=[a-b for a,b in zip(row,first,strict=True)]
                    else:assert [x+(n-1)*d for x,d in zip(first,step,strict=True)]==row
                    print(json.dumps(dict(op=name,n=n,fixed=fee,calls=dict(zip(fields,row,strict=True)))),flush=True)
    finally:
        s.terminate();s.wait(timeout=6)
