from grid import *
def ns(pid):
 return sum(int((x/'schedstat').read_text().split()[0]) for x in Path('/proc',str(pid),'task').iterdir())
with open(host+'-278idle.jsonl','x',buffering=1) as f:
 for arm in ['main','candidate','Kevy']:
  progs['Nazo']='try278' if arm=='candidate' else 'measured'
  with tempfile.TemporaryDirectory(dir=p) as td,serve('Kevy' if arm=='Kevy' else 'Nazo',1,Path(td)) as (port,pr,_):
   m=bench(port,pr,'GET',('single',1,1,1,64,4096,4096),751291)
   assert m['status']=='OK'
   c=ns(pr.pid);t=time.monotonic_ns();time.sleep(2);u=ns(pr.pid);wall=time.monotonic_ns()-t
   add(f,dict(host=host,arm=arm,idle_wall_ns=wall,idle_cpu_ns=u-c,idle_cpu_pct=(u-c)*100/wall))
