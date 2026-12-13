from pathlib import Path
import json,os,sys
# Explicit disjoint server/client CPU sets. No silent change in budget.
s,c=([int(x) for x in part.split(',')] for part in sys.argv[1:3])
assert len(s)==4 and len(c)==16 and len(set(s+c))==20
if '--dry' not in sys.argv:
    assert set(s+c)<=os.sched_getaffinity(0)
    def topo(i):
        d=Path(f'/sys/devices/system/cpu/cpu{i}/topology')
        return tuple((d/f).read_text().strip() for f in ('physical_package_id','core_id'))
    assert len(set(map(topo,s)))==4
    assert not set(map(topo,s)).intersection(map(topo,c))
    print(json.dumps({'server':s,'client':c,'topology':list(map(topo,s+c))}))
def substitute(file,edits):
    p=Path(file);src=p.read_text()
    for old,new in edits:
        assert src.count(old)==1,old
        src=src.replace(old,new)
    if file.endswith('.py'):compile(src,file,'exec')
    p.write_bytes(src.encode())
substitute('run.py',[('{168,170,172,174}',repr(set(s))),('set(range(176,192))',repr(set(c))),
          ("('cpu168','cpu170','cpu172','cpu174')",repr(tuple('cpu'+str(i) for i in s)))])
substitute('sessions.rs',[('(168 + t * 2)',repr(s)+'[t]')])
substitute('session_panel.py',[("binary='composed'", "binary='fixed'"),('{176}',repr({c[0]}))])
