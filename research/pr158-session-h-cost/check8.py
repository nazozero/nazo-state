"""Clock leaf: ordinary expiration and transaction boundaries, not a timer benchmark."""
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
import sys

sys.path.insert(0,str(Path("prf1/tools/redis_compat").resolve()))
from streams import server
from wire import Connection

for arm in sys.argv[1:]:
    with TemporaryDirectory() as d, server(Path("bin",arm).resolve(),Path(d)) as port:
        for version in (2,3):
            with closing(Connection(port,version)) as c:
                q=c.request
                key=b'k\x00'+bytes([version])
                assert q('PTTL',key)==[':', '-2']
                assert q('SET',key,'v','PX',60000)==['+','OK']
                assert q('MULTI')==['+','OK']
                for cmd in ['GET','PTTL','PTTL','GET']:
                    assert q(cmd,key)==['+','QUEUED']
                tag,rows=q('EXEC')
                assert tag=='*' and len(rows)==4 and rows[0]==rows[3]==['$', '76'],rows
                assert all(x[0]==':' and 0<int(x[1])<=60000 for x in rows[1:3]),rows
                assert q('PERSIST',key)==[':', '1']
                assert q('TTL',key)==[':', '-1']
                assert q('PEXPIREAT',key,1)==[':', '1']
                assert q('PTTL',key)==[':', '-2']
                print(arm,version,'ok',rows,flush=True)
