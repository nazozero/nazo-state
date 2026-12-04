# Diagnostic only. Same four serving CPUs and four client CPUs, two placements.
from pathlib import Path
import sys
d=Path('/tmp/nazo252')
# Keep the same loader/hashes and launch wrapper, then initialize the same test harness.
ldr=(d/'loader.py').read_text();exec(ldr[:ldr.index("src=(d/'jdk.py')")])
core=(d/'jdk.py').read_text().split("src=Path('/tmp/nazo251/trial.py')")[0]
exec(core.replace("Path(f'/proc/{proc.pid}/exe').resolve()==programs[arm]",'mapped(proc,programs[arm])').replace("(d/'identity.json').write_text","(d/'diagnostic-identity.json').write_text"))
import suite
shared=[73,75,77,78];separate=[80,82,84,86]
assert set(topo(i)[1] for i in separate).isdisjoint(topo(i)[1] for i in servers)
with (d/'jdk-placement.jsonl').open('x',buffering=1) as out:
 for r in range(8):
  for digit in ['0132','1203','2310','3021'][r%4]:
   arm,mode=[('Base','shared'),('Fast','shared'),('Base','separate'),('Fast','separate')][int(digit)]
   clients[:]=shared if mode=='shared' else separate;os.sched_setaffinity(0,set(clients))
   with mem(arm,4) as (port,srv):
    for ph in ('fill','get','mix'):drive(port,srv,128,524288,16,2048,74119+r,ph,1)
    m=drive(port,srv,128,524288,16,2048,74119+r,'verify',1)
    print(json.dumps(dict(r=r,arm=arm,placement=mode,m=m)),file=out)

