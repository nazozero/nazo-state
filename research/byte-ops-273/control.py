from grid import *
# Diagnostic only. Same baseline first/second labels and fixed workload for both.
cases=[('incr',1,8192,64,65536,'uniform'),('getex',1,8192,64,65536,'uniform'),('ttl',1,8192,64,65536,'uniform'),('exists',4,8192,64,65536,'zipf'),('rmw',4,1024,16384,16384,'uniform')]
with open(host+'-control.jsonl','x',buffering=1) as f:
 for r in range(6):
  for j,(work,n,keys,w,total,dist) in enumerate(cases):
   for arm in ['base','new'][::1 if (r+j+idx)%2==0 else -1]:
    z=run('abi',['nazo',work,n,keys,w,total//n,8,dist,881733+r,mask(native[:n]),0,'-',0],native[:n])
    assert z['oracle_passed'] and z['operations']==total
    add(f,dict(host=host,case='aa-'+work,r=r+1,arm=arm,qps=total*1e9/z['wall_ns']))
  arms=['generic','borrow','move'];j=(r+idx)%3
  for a in (arms[j:]+arms[:j])[::1 if idx==0 else -1]:
   cp=subprocess.run(['taskset','-c',mask(native[:4]),str(p/'ownership'),a,str(881733+r)],text=True,capture_output=True,check=True)
   ops,ns=map(int,cp.stdout.strip().split());assert ops==65536
   add(f,dict(host=host,case='owned-input',r=r+1,arm=a,qps=ops*1e9/ns))
