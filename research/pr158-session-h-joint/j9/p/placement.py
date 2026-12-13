"""Once, before *any* default arm is timed. No changes to server binaries."""
from pathlib import Path
from hashlib import sha256
import datetime,sys
def edit(p,edits):
    p=Path(p)
    b=p.read_bytes()
    s=b.decode()
    for a,v in edits:
        assert s.count(a)==1,(p,a)
        s=s.replace(a,v)
    if p.suffix=='.py':compile(s,str(p),'exec')
    print(p,sha256(b).hexdigest(),sha256(s.encode()).hexdigest())
    p.write_bytes(s.encode())
print(datetime.datetime.now(datetime.timezone.utc))
if sys.argv[1]=='native':
    assert not Path('out/nat').exists()
    edit('s8.py',[("'H_CORE')=='168'","'H_CORE')=='32'"),('str(168+i*2)','str(32+i*2)')])
    edit('native.sh',[('H_CORE=168','H_CORE=32')])
elif sys.argv[1]=='service':
    assert not Path('out/service.jsonl').exists()
    edit('tcp/run.py',[('{168, 170, 172, 174}','{32, 34, 36, 38}'),(repr(set(range(176,192))),repr(set(range(40,56))))])
    # /proc/stat cpu0..63 cannot be related to the host hardware identifiers.
    edit('tcp/run.py',[('steal=sum(sched())-sum(st) if len(st)==4 else None','steal=None')])
    edit('session_panel.py',[('{176}','{40}')])
    edit('sessions.rs',[('[168, 170, 172, 174][t]','[32, 34, 36, 38][t]')])
elif sys.argv[1]=='reader':
    assert not Path('out/read').exists()
    edit('counter_wire.py',[('{168,170,172,174}','{32,34,36,38}'),('{176,177,178,179}','{40,41,42,43}')])
    edit('session_panel.py',[('{176}','{40}')]) if Path('session_panel.py').is_file() else None
    edit('sessions.rs',[('[168, 170, 172, 174][t]','[32, 34, 36, 38][t]')])
else:raise ValueError()
