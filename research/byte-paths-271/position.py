from grid import *
arms=['prior','inside','new']
with open(host+'-position.jsonl','x',buffering=1) as f:
 for r in range(6):
  for j,(work,n,nk,nops) in enumerate([('rmw',4,1024,16384),('rmw',1,1024,16384)]):
   start=(r+j)%3
   for a in (arms[start:]+arms[:start])[::1 if idx==0 else -1]:
    seed=881733+r
    x=run(a+'-abi',['bytes',work,n,nk,16384,nops//n,8,'uniform',seed,mask(native[:n]),0,'-',0],native[:n])
    assert x['oracle_passed'] and x['operations']==nops
    add(f,dict(work=work+str(n),host=host,r=r+1,seed=seed,arm=a,qps=nops*1e9/x['wall_ns'],cpu_us=x['cpu_ns']/1000/nops,p99_us=x['api']['p99']/1000,verified=x['oracle_keys']))
