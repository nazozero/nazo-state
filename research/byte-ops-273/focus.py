from grid import *
# Both arms in the same executable, same public APIs and validation, no changes to the driver.
with open(host+'-focus.jsonl','x',buffering=1) as f:
 for r in range(6):
  for j,(w,num,nk) in enumerate([('rmw',16384,1024),('rmw',262144,1024),('getdel',8192,8192)]):
   for arm in ['base','new'][::1 if (r+j+idx)%2==0 else -1]:
    time.sleep(.4)
    z=run('abi',['nazo' if arm=='base' else 'bytes',w,4,nk,16384,num//4,8,'uniform',881733+r,mask(native[:4]),0,'-',0],native[:4])
    assert z['oracle_passed'] and z['operations']==num
    add(f,dict(host=host,r=r+1,case=w+str(num),arm=arm,ops=num,seed=881733+r,qps=num*1e9/z['wall_ns'],cpu_us=z['cpu_ns']/num/1000,p99_us=z['api']['p99']/1000))
