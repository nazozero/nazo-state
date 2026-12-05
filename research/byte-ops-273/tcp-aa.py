from grid import *
# Same main server, same client, fresh DB in every arm. This cannot waive a failing cell.
with open(host+'-netcheck.jsonl','x',buffering=1) as f:
 for r in range(6):
  for j,(op,cfg) in enumerate([('GET',('4K-pipeline',4,16,16,4096,4096,4096)),('EXPIRE',('512K',4,4,1,524288,128,128))]):
   for a in ['base','new'][::1 if (j+r+idx)%2==0 else -1]:
    progs['Nazo']='base-server'
    with tempfile.TemporaryDirectory(dir=p) as td,serve('Nazo',4,Path(td)) as (port,pr,_):
     z=bench(port,pr,op,cfg,751291+r);assert z['status']=='OK'
    add(f,dict(host=host,r=r+1,seed=751291+r,case=cfg[0]+'-'+op,arm=a)|z)
