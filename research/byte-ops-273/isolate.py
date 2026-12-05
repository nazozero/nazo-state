from grid import *
# Three arms: production, revision before placement change, revised placement.
# Include a baseline comparison and F/G pairs over the same seed and schedule.
arms=['base','packed','separated']
with open(host+'-placement.jsonl','x',buffering=1) as f:
 for r in range(6):
  for j,(work,n,keys,width,total,dist) in enumerate([('exists',4,8192,64,65536,'zipf'),('incr',1,8192,64,65536,'uniform'),('rmw',4,1024,16384,262144,'uniform'),('net',16,4096,4096,4096,'uniform')]):
   i=(r+j)%3
   for a in (arms[i:]+arms[:i])[::1 if idx==0 else -1]:
    if work=='net':
     progs['Nazo']={'base':'base-server','packed':'packed-server','separated':'new-server'}[a]
     with tempfile.TemporaryDirectory(dir=p) as td,serve('Nazo',4,Path(td)) as (port,pr,_):
      x=bench(port,pr,'GET',('4K-pipeline',4,16,16,width,total,keys),751291+r);assert x['status']=='OK'
     q=x['qps']
    else:
     time.sleep(.4)
     x=run('packed-abi' if a=='packed' else 'abi',['nazo' if a=='base' else 'bytes',work,n,keys,width,total//n,8,dist,881733+r,mask(native[:n]),0,'-',0],native[:n])
     assert x['oracle_passed'] and x['operations']==total;q=total*1e9/x['wall_ns']
    add(f,dict(host=host,r=r+1,arm=a,case=work,qps=q))
