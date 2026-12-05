from grid import *
def sample(engine,ops,seed):
 x=run('new-abi',[engine,'rmw',4,1024,16384,ops//4,8,'uniform',seed,mask(native[:4]),0,'-',0],native[:4])
 assert x['oracle_passed'] and x['operations']==ops
 return dict(qps=ops*1e9/x['wall_ns'],cpu_us=x['cpu_ns']/ops/1000,wall_ms=x['wall_ns']/1e6,p99_us=x['api']['p99']/1000)
with open(host+'-identical.jsonl','x',buffering=1) as f:
 for r in range(6):
  seed=881733+r
  cases=['aa-unequal','aa-equal','matched-short','matched-long']
  for j in range(4):
   case=cases[(r+j+idx)%4];ops=262144 if case=='matched-long' else 16384
   arms=(['first','second'] if case.startswith('aa') else ['base','new'][::1 if (r+idx)%2==0 else -1])
   for pos,a in enumerate(arms):
    if pos==0 or case!='aa-unequal':time.sleep(.4)
    engine='nazo' if a=='base' else 'bytes'
    add(f,dict(host=host,r=r+1,case=case,arm=a,pos=pos,ops=ops,seed=seed)|sample(engine,ops,seed))
