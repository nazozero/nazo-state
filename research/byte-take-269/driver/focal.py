from grid import *
cases=[('owned',31,8192,65536),('replace',31,8192,65536),('owned',64,8192,65536),('replace',64,8192,65536),('getdel',16384,1024,1024),('getdel',16384,8192,8192)]
arms=['base','old120','new']
with open(host+'-focal.jsonl','x',buffering=1) as f:
 for r in range(3):
  for j,(work,width,keys,total) in enumerate(cases):
   start=(r+j)%3
   for arm in (arms[start:]+arms[:start])[::1 if idx==0 else -1]:
    binary='abi-old' if arm=='old120' else 'abi'
    x=run(binary,['nazo' if arm=='base' else 'bytes',work,4,keys,width,total//4,8,'uniform',881733+r,mask(native[:4]),0,'-',0],native[:4])
    assert x['operations']==total and x['oracle_passed']
    add(f,dict(host=host,r=r+1,seed=881733+r,arm=arm,cmd=work,width=width,space=keys,ops=total,qps=total*1e9/x['wall_ns'],cpu_us=x['cpu_ns']/total/1000,memory=x['memory_after'],latency=x['api'],verified=x['oracle_keys']))
