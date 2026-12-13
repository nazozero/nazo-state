"""Real uninstrumented server access, eviction, deadline and no-touch controls."""
import json,sys,subprocess as sp,time
from pathlib import Path
from memory_wire import connect
sys.path.insert(0,str(Path('anchor/tools/redis_compat').resolve()))
from memory_controls import access,eviction
for arm in sys.argv[1:]:
    for version in (2,3):
        with sp.Popen(['tcp/bin/'+arm,'127.0.0.1:0','64'],stdout=sp.PIPE,text=True) as proc:
            try:
                address=proc.stdout.readline().strip()
                port=int(address.rsplit(':',1)[1])
                access(port,version)
                evicted=eviction(port,version)
                with connect(address) as q:
                    assert q('CONFIG','SET','maxmemory-policy','allkeys-lru','maxmemory',0)==b'+OK'
                    assert q('SET',b'k\0age',b'd\xff','PX',250)==b'+OK'
                    deadline=q('PEXPIRETIME',b'k\0age')
                    assert deadline>0,deadline
                    assert q('MGET',b'k\0age',b'nil',b'k\0age')==[b'd\xff',None,b'd\xff']
                    assert q('PEXPIRETIME',b'k\0age')==deadline
                    time.sleep(.36)
                    pair=[q('GET',b'k\0age'),q('PTTL',b'k\0age')]
                    assert pair==[None,-2],pair
                print(json.dumps(dict(arm=arm,access_and_eviction_protocol=version,eviction=evicted,
                    ttl_protocol=2,deadline=deadline,final=pair)),flush=True)
            finally:
                proc.terminate();proc.wait(10)
