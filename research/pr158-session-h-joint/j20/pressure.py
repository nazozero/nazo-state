"""Screen for excess run-queue wait without a server, before further scheduling."""
import json,os,time,statistics,random,concurrent.futures
from pathlib import Path
def pin(i):
    os.sched_setaffinity(0,[i])
    s=Path('/proc/self/schedstat')
    t0,w0,n0=map(int,s.read_text().split())
    t=time.monotonic_ns()
    while time.monotonic_ns()-t<150_000_000:
        pass
    t1,w1,n1=map(int,s.read_text().split())
    return dict(cpu=i,run=t1-t0,wait=w1-w0,context=n1-n0)
pool=sorted(os.sched_getaffinity(0))
rng=random.Random(15820)
all=[]
with concurrent.futures.ProcessPoolExecutor(6) as workers:
    for r in range(3):
        rng.shuffle(pool)
        all.extend(workers.map(pin,pool))
print(json.dumps(all,separators=(',',':')))
