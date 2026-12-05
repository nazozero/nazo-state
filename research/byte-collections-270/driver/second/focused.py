from grid import *
arms=['base','previous','packed','legacy','field','new']
cases=[('rmw',64,1,8192,65536),('xx',64,1,8192,65536),('exists',64,1,8192,65536),('getdel',16384,4,8192,8192),('persist',64,4,8192,8192),('owned',31,4,8192,65536)]
with open(host+'-focus.jsonl','x',buffering=1) as f:
 for r in range(6):
  for j,(work,width,n,space,num) in enumerate(cases):
   off=(r+j)%len(arms)
   for arm in (arms[off:]+arms[:off])[::1 if idx==0 else -1]:
    binary={'previous':'abi-direct','field':'abi-field','packed':'abi-packed'}.get(arm,'abi')
    engine={'base':'nazo','legacy':'bytes_legacy'}.get(arm,'bytes')
    x=run(binary,[engine,work,n,space,width,num//n,8,'uniform',881733+r,mask(native[:n]),0,'-',0],native[:n])
    assert x['operations']==num and x['oracle_passed']
    add(f,dict(host=host,r=r+1,seed=881733+r,arm=arm,cmd=work,width=width,n=n,space=space,ops=num,qps=num*1e9/x['wall_ns'],cpu_us=x['cpu_ns']/num/1000,api=x['api'],memory=x['memory_after'],verified=x['oracle_keys']))
