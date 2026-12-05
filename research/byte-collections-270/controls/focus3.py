from grid import *
arms=['base','previous','revision2','new']
with open(host+'-focus.jsonl','x',buffering=1) as f:
 for r in range(6):
  for j,(cmd,w,n,num) in enumerate([('rmw',64,1,65536),('xx',64,1,65536),('exists',64,1,65536),('persist',64,4,8192),('renew',64,4,8192),('getdel',16384,4,8192),('owned',31,4,65536)]):
   q=(r+j)%len(arms)
   for a in (arms[q:]+arms[:q])[::1 if idx==0 else -1]:
    x=run({'previous':'abi-direct','revision2':'abi-second'}.get(a,'abi'),['nazo' if a=='base' else 'bytes',cmd,n,8192,w,num//n,8,'uniform',881733+r,mask(native[:n]),0,'-',0],native[:n])
    assert x['operations']==num and x['oracle_passed']
    add(f,dict(host=host,r=r+1,cmd=cmd,arm=a,width=w,space=8192,n=n,ops=num,seed=881733+r,qps=num*1e9/x['wall_ns'],cpu_us=x['cpu_ns']/num/1000,verified=x['oracle_keys']))
