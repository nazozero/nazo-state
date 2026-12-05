from grid import *
import re
def samples(r,arm):
 seed=881733+r
 env=os.environ.copy()
 if arm=='inside':env['NAZO_INSIDE']='1'
 cp=subprocess.run(['taskset','-c',mask(native[:4]),str(p/'diag-abi'),'nazo' if arm=='generic' else 'bytes','rmw','4','1024','16384','4096','8','uniform',str(seed),mask(native[:4]),'0','-','0'],env=env,capture_output=True,text=True,check=True)
 z=json.loads(cp.stdout.splitlines()[-1]);assert z['oracle_passed'] and z['operations']==16384
 v=[json.loads(l[7:]) for l in cp.stderr.splitlines() if l.startswith('PHASES ')]
 assert len(v)==4
 raw=list(map(sum,zip(*v)));n=raw[6];assert n==2048
 return dict(seed=seed,ops=16384,samples=n,qps=16384e9/z['wall_ns'],cpu_us=z['cpu_ns']/16384000,**{name:raw[i]/n for i,name in enumerate(['alloc_ns','copy_ns','verify_ns','drop_ns','wait_ns','total_ns','unused','timer_ns']) if i!=6})
with open(host+'-phase.jsonl','x',buffering=1) as f:
 for r in range(8):
  seed=751291+r
  for j,(count,space) in enumerate([(4096,4096),(65536,65536)]):
   for pos,a in enumerate(['copied','iov'][::1 if (r+j+idx)%2==0 else -1]):
    progs['Nazo']='diag-server'
    if a=='iov':os.environ['NAZO_IOV']='1'
    else:os.environ.pop('NAZO_IOV',None)
    with tempfile.TemporaryDirectory(dir=p) as td,serve('Nazo',4,Path(td)) as (port,pr,_):
     z=bench(port,pr,'GET',('exact',4,16,16,4096,count,space),seed);assert z['status']=='OK'
    add(f,dict(host=host,r=r+1,case='same-server-'+str(count),arm=a,pos=pos,seed=seed)|z)
  arms=['generic','outside','inside'];start=(r+idx)%3
  for pos,a in enumerate((arms[start:]+arms[:start])[::1 if idx==0 else -1]):
   add(f,dict(host=host,r=r+1,case='phase-rmw',arm=a,pos=pos)|samples(r,a))
