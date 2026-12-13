"""Only driver work outside timed intervals. Leave raw samples and all comparison cells intact."""
from pathlib import Path
from hashlib import sha256
import sys
extra='''
def wait_snapshot(pid):
    by_tid={}
    for t in P('/proc',str(pid),'task').iterdir():
        try:
            by_tid[t.name]=tuple(map(int,(t/'schedstat').read_text().split()[:3]))
        except (FileNotFoundError,ProcessLookupError):continue
    return by_tid
def wait_delta(before,now):
    delta=[[b-a for a,b in zip(before[tid],now[tid])] for tid in sorted(now.keys() & before.keys())]
    # Stable threads only. A transient thread is not counted as zero wait.
    return dict(runtime_ns=sum(s[0] for s in delta),wait_ns=sum(s[1] for s in delta),
                max_wait_ns=max((s[1] for s in delta),default=0),
                slices=sum(s[2] for s in delta),active=len(delta),
                churn=len(before.keys() ^ now.keys()))
'''
for name in sys.argv[1:]:
    p=Path(name)
    orig=p.read_bytes()
    s=orig.decode()
    for a,b in [
        ('def sched():',extra+'def sched():'),
        ('                st=sched()','                ws=wait_snapshot(s.pid);wc=wait_snapshot(c.pid)\n                st=sched()'),
        ('steal=sum(sched())-sum(st)','steal=sum(sched())-sum(st) if len(st)==4 else None'),
        ('                end=memory(s.pid)','                dw=wait_delta(ws,wait_snapshot(s.pid));dc=wait_delta(wc,wait_snapshot(c.pid))\n                end=memory(s.pid)'),
        ('steal_ticks=steal','steal_ticks=steal,server_sched=dw,client_sched=dc')]:
        assert s.count(a)==1,(a,s.count(a))
        s=s.replace(a,b)
    compile(s,str(p),'exec')
    p.write_bytes(s.encode())
    print(name,sha256(orig).hexdigest(),sha256(p.read_bytes()).hexdigest())
