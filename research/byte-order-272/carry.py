from grid import *
# Each treatment starts with a fixed quiet interval. Same AB/BA orientation in
# all treatments for one seed; orientation and treatment order cross on hosts.
from pathlib import Path
def apply(arm,work,seed,diag=False):
 n=1024 if work in ['delete','getdel','nx_miss'] else 16384
 cp=subprocess.run(['taskset','-c',mask(native[:4]),str(p/('diag-abi' if diag else 'new-abi')),'nazo' if arm=='base' else 'bytes',work,'4','1024','16384',str(n//4),'8','uniform',str(seed),mask(native[:4]),'0','-','0'],capture_output=True,text=True,check=True)
 x=json.loads(cp.stdout.splitlines()[-1]);assert x['oracle_passed'] and x['operations']==n
 ret=dict(qps=n*1e9/x['wall_ns'],cpu_us=x['cpu_ns']/n/1000,p99_us=x['api']['p99']/1000,ops=n)
 if diag:
  vals=[json.loads(l[7:]) for l in cp.stderr.splitlines() if l.startswith('PHASES ')];assert len(vals)==4
  z=list(map(sum,zip(*vals)));samples=z[6];assert samples==2048
  ret.update({k:z[j]/samples for j,k in enumerate(['alloc_ns','copy_ns','verify_ns','drop_ns','wait_ns','total_ns','skip','floor_ns']) if j!=6})
 return ret
def prefix(arms,seed):
 for j,w in enumerate(['owned','replace','delete','exists','getdel','incr','nx_miss','xx']):
  for a in arms[::1 if j%2==0 else -1]:apply(a,w,seed)
with open(host+'-carry.jsonl','x',buffering=1) as f:
 for r in range(6):
  arms=['base','new'][::1 if (r+idx)%2==0 else -1];seed=881733+r
  for j in range(3):
   case=['idle','warm','cool'][(j+r+idx)%3]
   for diag in [False,True][::1 if (r+idx)%2==0 else -1]:
    time.sleep(.4)
    if case!='idle':prefix(arms,seed)
    if case=='cool':time.sleep(.4)
    for pos,a in enumerate(arms):add(f,dict(case=case+('-diag' if diag else '-exact'),host=host,r=r+1,arm=a,pos=pos,seed=seed)|apply(a,'rmw',seed,diag))
