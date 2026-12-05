from grid import *
arms=['base','handles','direct']
with open(host+'-gate.jsonl','x',buffering=1) as f:
 for r in range(3):
  for j,role in enumerate(['embedded','tcp','size']):
   start=(r+j)%3
   for a in (arms[start:]+arms[:start])[::1 if idx==0 else -1]:
    if role=='embedded':
     v=run('abi-direct' if a=='direct' else 'abi',['nazo' if a=='base' else 'bytes','persist',4,8192,64,2048,8,'uniform',881733+r,mask(native[:4]),0,'-',0],native[:4]);assert v['operations']==8192 and v['oracle_passed']; m=dict(qps=8192e9/v['wall_ns'],cpu_us=v['cpu_ns']/8192/1000)
    else:
     progs['Nazo']={'base':'base-server','handles':'new-server','direct':'direct-server'}[a]
     with tempfile.TemporaryDirectory(dir=p) as td,serve('Nazo',4,Path(td)) as (port,pr,_):
      if role=='tcp':m=bench(port,pr,'PERSIST',('tail',4,16,1,64,131072,131072),751291+r)
      else:
       profile=('size',4,16,1,64,4096,1048576)
       assert bench(port,pr,'PRIME',profile,751291+r)['verified']==1048576
       m=bench(port,pr,'GET',profile,751291+r)
      assert m['status']=='OK'
    add(f,dict(r=r+1,host=host,arm=a,role=role)|m)
