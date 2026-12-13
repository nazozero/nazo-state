"""Unmodified public diagnostics checks on default Linux binaries.
Fault controls use an isolated child-only counter. No timing evidence."""
import os,subprocess as sp, json,sys,struct,tempfile
from pathlib import Path
sys.path.insert(0,str(Path('thread/tools/redis_compat').resolve()))
from diagnostics import observations,slow_cpu
from wire import Connection
from contextlib import closing

def gate(arm,mode,version,deny):
    with tempfile.TemporaryDirectory() as tmp,tempfile.TemporaryFile() as f:
        cmd=['tcp/bin/'+arm,'127.0.0.1:0','128']
        if mode!='memory':cmd+=[tmp+'/state',mode]
        env=os.environ.copy()
        f.truncate(4096)
        if deny:env.update(LD_PRELOAD=str(Path('libdeny.so').resolve()),H_PROFILE_FD=str(f.fileno()))
        with sp.Popen(cmd,stdout=sp.PIPE,env=env,pass_fds=[f.fileno()],text=True) as pr:
            try:
                addr=pr.stdout.readline().strip()
                port=int(addr.rsplit(':',1)[1])
                if deny:
                    with closing(Connection(port,version)) as c:res={'cpu':slow_cpu(c)}
                    events=struct.unpack('13Q',os.pread(f.fileno(),104,0))
                    assert events[10]>0 and events[9]>=events[10],events
                    res.update(fallback=events[9],denied=events[10])
                else:
                    res=observations(port,version)
                    res.pop('hot',None)
                assert pr.poll() is None
                print(json.dumps(dict(arm=arm,mode=mode,resp=version,**res)),flush=True)
            finally:
                pr.terminate()
                pr.wait(8)
for arm in sys.argv[1:]:
    for mode in ['memory','write','sync']:
        for version in (2,3):gate(arm,mode,version,False)
    if arm=='thread':gate(arm,'memory',2,True)
