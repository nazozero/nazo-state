from grid import *
phase=sys.argv[2]
arms=sys.argv[3:]
with open(host+'-'+phase+'.jsonl','x',buffering=1) as f:
 for r in range(6):
  for j,work in enumerate(['get','get-long','rmw','getdel']):
   q=(r+j)%len(arms)
   for a in (arms[q:]+arms[:q])[::1 if idx==0 else -1]:
    seed=(751291 if work.startswith('get') and work!='getdel' else 881733)+r
    if work in ('get','get-long'):
     count=4096 if work=='get' else 65536
     progs['Nazo']=a+'-server'
     with tempfile.TemporaryDirectory(dir=p) as td,serve('Nazo',4,Path(td)) as (port,pr,_):
      z=bench(port,pr,'GET',('focus',4,16,16,4096,count,count),seed)
      assert z['status']=='OK'
    else:
     nk=1024 if work=='rmw' else 8192;count=16384 if work=='rmw' else 8192
     z=run('prior-abi' if a=='base' else a+'-abi',['nazo' if a=='base' else 'bytes',work,4,nk,16384,count//4,8,'uniform',seed,mask(native[:4]),0,'-',0],native[:4])
     assert z['operations']==count and z['oracle_passed']
     z=dict(qps=count*1e9/z['wall_ns'],cpu_us=z['cpu_ns']/1000/count,p99_us=z['api']['p99']/1000,verified=z['oracle_keys'])
    add(f,z|dict(host=host,r=r+1,seed=seed,work=work,count=count,arm=a))
