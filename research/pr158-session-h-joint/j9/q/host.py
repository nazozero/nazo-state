"""Read-only per-logical-CPU scheduler deltas. Includes other tenants. Never used to drop windows."""
import sys,json,os,time
from pathlib import Path
def snapshot():
    return {int(x[3:]):tuple(map(int,v[-3:])) for x,*v in map(str.split,Path('/proc/schedstat').read_text().splitlines()) if x.startswith('cpu') and x[3:].isdigit() and int(x[3:]) in os.sched_getaffinity(0)}
for _ in range(int(sys.argv[1])):
    start=time.monotonic_ns()
    before=snapshot()
    time.sleep(float(sys.argv[2]))
    after=snapshot()
    ns=time.monotonic_ns()-start
    print(json.dumps(dict(time=time.time_ns(),ns=ns,deltas={str(n):[x-y for x,y in zip(after[n],before[n])] for n in sorted(before)}),separators=(',',':')),flush=True)
