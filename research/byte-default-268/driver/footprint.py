from grid import *
with open(host+'-size.jsonl','x',buffering=1) as f:
 for r in range(3):
  for width in [31,64,81]:
   for arm in ['base','new'][::1 if (r+idx+width)%2==0 else -1]:
    progs['Nazo']=arm+'-server'
    row=dict(host=host,r=r+1,seed=751291+r,arm=arm,panel='size',profile='million-new-instance',cores=4,n=16,pipe=1,space=1048576,cmd='GET',width=width)
    cfg=('size',4,16,1,width,4096,1048576)
    with tempfile.TemporaryDirectory(dir=p) as td,serve('Nazo',4,Path(td)) as (port,proc,_):
     assert bench(port,proc,'PRIME',cfg,row['seed'])['verified']==1048576
     add(f,row|bench(port,proc,'GET',cfg,row['seed']))
