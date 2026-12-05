from grid import *
with open(host+'-api.jsonl','x',buffering=1) as f:
 for r in range(6):
  seed=881733+r
  for j,(w,width,n,keys,num) in enumerate([('getex',64,1,8192,65536),('ttl',64,1,8192,65536),('getex',16384,4,1024,16384)]):
   arms=['nazo','bytes_legacy','bytes'];i=(r+j)%3
   for a in (arms[i:]+arms[:i])[::1 if idx==0 else -1]:
    z=run('api-abi',[a,w,n,keys,width,num//n,8,'uniform',seed,mask(native[:n]),0,'-',0],native[:n])
    assert z['oracle_passed'] and z['operations']==num
    add(f,dict(host=host,r=r+1,arm=a,case=w+str(width),qps=num*1e9/z['wall_ns'],cpu_us=z['cpu_ns']/num/1000,seed=seed))
