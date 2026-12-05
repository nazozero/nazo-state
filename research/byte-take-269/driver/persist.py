from grid import *
# Rotate four arms across four rounds per host; each arm occupies every slot.
arms=['base','old120','indirect-expiry','new']
cfg=('persist',4,16,1,64,131072,131072)
with open(host+'-persist.jsonl','x',buffering=1) as f:
 for r in range(4):
  for arm in (arms[r:]+arms[:r])[::1 if idx==0 else -1]:
   progs['Nazo']=arm+'-server'
   with tempfile.TemporaryDirectory(dir=p) as td,serve('Nazo',4,Path(td)) as (port,proc,_):
    m=bench(port,proc,'PERSIST',cfg,982005+r);add(f,dict(r=r+1,host=host,arm=arm,seed=982005+r)|m)
