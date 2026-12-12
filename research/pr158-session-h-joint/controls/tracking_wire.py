"""Compare the same checked-in protocol contract and all invalidations with the parent."""
from pathlib import Path
from tempfile import TemporaryDirectory
import sys,hashlib,json
sys.path.insert(0,'hbase/tools/redis_compat')
from client_tracking import suite
from streams import server
from wire import Connection
from contextlib import closing
from diagnostics import slow_cpu

if __name__=='__main__':
    ref={}
    modes=(None,'write-group','sync-group')
    for a in sys.argv[1:]:
        binary=str(Path(a,'target-builtin/release/nazo-state-server').resolve())
        for m in modes:
            with TemporaryDirectory() as d,server(binary,Path(d),m) as port:
                for v in (2,3):
                    got=suite(port,v)
                    want=ref.setdefault((m,v),got)
                    assert len(got)==len(want)>0
                    bad=[(i,r,t) for i,(r,t) in enumerate(zip(got,want)) if r!=t]
                    print(json.dumps(dict(arm=a,mode=m or 'memory',resp=v,n=len(got),different=len(bad),
                          digest=hashlib.sha256(json.dumps(got,sort_keys=True).encode()).hexdigest(),bad=bad[:1])),flush=True)
                    assert not bad
        with TemporaryDirectory() as d,server(binary,Path(d)) as port:
            for v in (2,3):
                with closing(Connection(port,v)) as c:
                    observed=slow_cpu(c)
                    print(json.dumps(dict(arm=a,mode='memory',resp=v,slow=observed)),flush=True)
