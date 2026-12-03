import os,sys,tempfile
from pathlib import Path
from services import image,put,serving,cmd
for exe in sys.argv[2:]:
    with tempfile.TemporaryDirectory() as tmp:
        p=Path(tmp)/'state.wal';now=1700000000*10**9
        data=image(b'\x03'+put(b'equal',b'prior')+put(b'equal',b'value',now)+put(b'next',b'value',now+10**9))
        p.write_bytes(data)
        os.environ['LD_PRELOAD']=sys.argv[1]
        with serving(exe,tmp,'sync') as (f,e):
            assert f and cmd(f,b'GET',b'equal') is None and cmd(f,b'PTTL',b'equal')==b':-2'
            assert cmd(f,b'GET',b'next')==b'value' and cmd(f,b'PTTL',b'next')==b':1000'
        del os.environ['LD_PRELOAD']
        assert p.read_bytes()==data
        print(exe,'exact deadline absent, +1 second present with PTTL=1000')

