from grid import *
arms=['previous','new','once']
with open(host+'-expiry-once.jsonl','x',buffering=1) as f:
 for r in range(6):
  for j,(cmd,w,n,num) in enumerate([('persist',64,4,8192),('renew',64,4,8192),('rmw',64,1,65536),('exists',64,1,65536),('xx',64,1,65536),('getdel',16384,4,8192)]):
   q=(r+j)%3
   for a in (arms[q:]+arms[:q])[::1 if idx==0 else -1]:
    x=run({'previous':'abi-direct','new':'abi','once':'abi-once'}[a],['bytes',cmd,n,8192,w,num//n,8,'uniform',881733+r,mask(native[:n]),0,'-',0],native[:n])
    assert x['operations']==num and x['oracle_passed']
    add(f,dict(host=host,r=r+1,cmd=cmd,arm=a,operations=num,seed=881733+r,qps=num*1e9/x['wall_ns'],cpu_us=x['cpu_ns']/num/1000,verified=x['oracle_keys']))
