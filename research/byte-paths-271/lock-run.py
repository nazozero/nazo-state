from grid import *
with open(host+'-lock.jsonl','x',buffering=1) as f:
 for r in range(6):
  for a in ['inside','outside'][::1 if (r+idx)%2==0 else -1]:
   env=os.environ.copy()
   if a=='outside':env['NAZO_DIAG_OUTSIDE']='1'
   call=['taskset','-c',mask(native[:4]),str(p/'diag-abi'),'bytes','rmw','4','1024','16384','4096','8','uniform',str(881733+r),mask(native[:4]),'0','-','0']
   cp=subprocess.run(call,capture_output=True,text=True,env=env,check=True);x=json.loads(cp.stdout.strip().splitlines()[-1]);assert x['oracle_passed'] and x['operations']==16384
   counters=[list(map(int,l.split()[1:])) for l in cp.stderr.splitlines() if l.startswith('LOCK ')]
   ops,n,wait,hold=map(sum,zip(*counters));assert ops==16384 and n==512
   add(f,dict(host=host,r=r+1,arm=a,work='lock',count=ops,samples=n,wait_ns=wait/n,hold_ns=hold/n,qps=ops*1e9/x['wall_ns'],cpu_us=x['cpu_ns']/1000/ops))
