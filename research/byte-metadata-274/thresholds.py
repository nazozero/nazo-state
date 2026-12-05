from grid import *
from statistics import median
cases=[('nx_miss',1,64,8192,'uniform'),('rmw',1,64,8192,'uniform'),('getex',1,64,8192,'uniform'),('incr',4,64,8192,'zipf'),('rmw',4,16384,1024,'uniform'),('getdel',4,16384,1024,'uniform'),('exists',4,64,8192,'zipf')]
net=[('SETEX',16,16,64,4096),('GET',16,16,4096,4096),('DEL',16,16,4096,4096),('GETDEL',4,1,524288,128)]
with open(host+'-thresholds.jsonl','x',buffering=1) as f:
 for r in range(3):
  for j,(work,n,w,k,dist) in enumerate(cases):
   total=min(32768,k) if work in ('nx_miss','getdel') else (16384 if w>=4096 else 65536)
   for arm in ['nazo','bytes'][::1 if (r+j+idx)%2==0 else -1]:
    x=run('abi',[arm,work,n,k,w,total//n,8,dist,881733+r,mask(native[:n]),0,'-',0],native[:n]);assert x['operations']==total and x['oracle_passed']
    add(f,dict(r=r,case=f'{work}-{n}-{w}-{dist}',arm=arm,qps=total*1e9/x['wall_ns'],cpu=x['cpu_ns']/total))
  for j,(cmd,n,pi,w,ops) in enumerate(net):
   for arm in ['base','new'][::1 if (r+j+idx)%2==0 else -1]:
    progs['Nazo']=arm+'-server'
    with tempfile.TemporaryDirectory(dir=p) as td,serve('Nazo',4,Path(td)) as (port,proc,_):
     x=bench(port,proc,cmd,('target',4,n,pi,w,ops,ops),751291+r);assert x['status']=='OK';add(f,dict(r=r,case=f'tcp-{cmd}-{n}-{w}',arm=arm,**x))
