from grid import *
with open(host+'-epochs.jsonl','x',buffering=1) as f:
 for r in range(6):
  for pos,a in enumerate(['base','new'][::1 if (r+idx)%2==0 else -1]):
   time.sleep(.4);seed=881733+r
   cp=subprocess.run(['taskset','-c',mask(native[:4]),str(p/'epoch-abi'),'nazo' if a=='base' else 'bytes','rmw','4','1024','16384','65536','8','uniform',str(seed),mask(native[:4]),'0','-','0'],capture_output=True,text=True,check=True)
   x=json.loads(cp.stdout.splitlines()[-1]);assert x['operations']==262144 and x['oracle_passed']
   vals=[json.loads(l[6:])for l in cp.stderr.splitlines() if l.startswith('EPOCH ')];assert len(vals)==4
   assert sum(z[6] for worker in vals for z in worker)==32768
   for cat,label in enumerate(['first-key','early-repeat','next-repeat','late-repeat']):
    z=[sum(worker[cat][j] for worker in vals) for j in range(8)]
    add(f,dict(host=host,r=r+1,case=label,arm=a,pos=pos,seed=seed,qps=262144e9/x['wall_ns'],samples=z[6],**{k:z[j]/z[6] for j,k in enumerate(['alloc_ns','copy_ns','verify_ns','drop_ns','wait_ns','total_ns','skip','floor_ns']) if j!=6}))
