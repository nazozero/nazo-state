from grid import *
with open(host+'-confirm.jsonl','x',buffering=1) as f:
 for r in range(6):
  seed=881733+r
  for j in range(2):
   delayed=(r+j+idx)%2
   for pos,a in enumerate(['base','new'][::1 if (r+idx)%2==0 else -1]):
    time.sleep(.4)
    env=os.environ.copy()
    if delayed:env['DELAY_HALF_KEYS']='1'
    cp=subprocess.run(['taskset','-c',mask(native[:4]),str(p/'equal-abi'),'nazo' if a=='base' else 'bytes','rmw','4','1024','16384','65536','8','uniform',str(seed),mask(native[:4]),'0','-','0'],capture_output=True,text=True,check=True,env=env)
    x=json.loads(cp.stdout.splitlines()[-1]);assert x['operations']==262144 and x['oracle_passed']
    vals=[json.loads(l[6:])for l in cp.stderr.splitlines() if l.startswith('EPOCH ')];assert len(vals)==4 and sum(z[6] for worker in vals for z in worker)==32768
    for cat,label in enumerate(['first-key','early-repeat','next-repeat','late-repeat','late-first']):
     z=[sum(worker[cat][i] for worker in vals) for i in range(8)]
     if not z[6]:assert cat==4 and not delayed;continue
     add(f,dict(host=host,r=r+1,case=('defer-' if delayed else 'uniform-')+label,arm=a,pos=pos,seed=seed,qps=262144e9/x['wall_ns'],samples=z[6],**{k:z[i]/z[6] for i,k in enumerate(['alloc_ns','copy_ns','verify_ns','drop_ns','skip','total_ns','n','floor_ns']) if i not in (4,6)}))
