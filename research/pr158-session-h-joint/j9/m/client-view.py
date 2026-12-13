"""The observer is a separate connection. Never use the last command to authorize."""
from contextlib import contextmanager
import json,sys,subprocess as sp,tempfile,hashlib,re
from pathlib import Path
sys.path.append('../sq6-a')
from memory_wire import connect
def check(arm,sentinel):
    rows=[]
    with tempfile.TemporaryDirectory() as tmp:
        cli=[f'tcp/bin/{arm}','127.0.0.1:0','128']
        if sentinel:cli+=['--sentinel','--sentinel-config-file',str(Path(tmp)/'sentinel.json')]
        with sp.Popen(cli,stdout=sp.PIPE,text=True) as server:
          try:
            addr=server.stdout.readline().strip()
            assert addr
            with connect(addr) as send,connect(addr) as get:
                number=send('client','id')
                assert type(number) is int
                def last():
                    row=next(line for line in get('CLIENT','LIST').splitlines() if line.startswith(b'id=%d '%number))
                    return re.search(rb' cmd=(\S+)',row)[1].decode()
                assert last()=='client|id'
                rows0=[('PING',),('gEt','k'),('GET','k'),(b'GET\0','k'),('config','get','timeout'),('client','getname'),('client','unknown123'),('GETDEL','empty'),('not-real',),('CLIENT','SETNAME','test'),('COMMAND','COUNT'),(b'\xff',),('EXPIREAT','k','1'),('PING','x')]
                if sentinel:
                    # These names are intentionally reported on CLIENT LIST even
                    # for commands that are unavailable on a Sentinel instance.
                    src=Path('anchor/crates/nazo-state-server/src/client.rs').read_text()
                    part=src.split('fn record_command(')[1].split('if let Some((_, metadata))')[0]
                    attempts=re.findall('b"([a-z]+)"',part)
                    assert len(attempts)==50
                    rows0+=[(n.upper(),) for n in attempts]
                else:
                    rows0 += [('SET',b'k\0',b'\xff'),('GET',b'k\0'),('GET',),('MULTI',),('GET',b'k\0'),('EXEC',),('EVAL',b"return redis.call('GET',KEYS[1])",'1',b'k\0')]
                for cmd in rows0:
                    ans=send(*cmd)
                    name=last()
                    rows.append((name,repr(ans)))
                    if sentinel and cmd[0] in ('GET','GETDEL'):
                        assert ans.startswith(b'-ERR') and name==cmd[0].lower()
                    if not sentinel and cmd[0]=='EXEC':assert ans==[b'\xff']
                    if not sentinel and cmd[0]=='EVAL':assert ans==b'\xff'
                if sentinel:assert [n for n,_ in rows[-50:]]==attempts
            assert server.poll() is None
          finally:server.terminate();server.wait(timeout=6)
    h=hashlib.sha256(json.dumps(rows).encode()).hexdigest()
    print(json.dumps(dict(arm=arm,sentinel=sentinel,count=len(rows),sha256=h,verbs=[n for n,_ in rows])),flush=True)
    return rows
for mode in (False,True):
    anchor=None
    for name in sys.argv[1:]:
        v=check(name,mode)
        if anchor is None:anchor=v
        else:assert anchor==v,[(i,x,y) for i,(x,y) in enumerate(zip(anchor,v)) if x!=y][:2]
