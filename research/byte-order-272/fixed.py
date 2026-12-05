from grid import *
with open(host+'-fixed.jsonl','x',buffering=1) as f:
 for r in range(6):
  seed=751291+r;arms=['base','new'][::1 if (r+idx)%2==0 else -1]
  for j in range(2):
   repeat=[1,16][(r+idx+j)%2]
   for pos,a in enumerate(arms):
    progs['Nazo']=a+'-server'
    with tempfile.TemporaryDirectory(dir=p) as td,serve('Nazo',4,Path(td)) as (port,pr,_):
     env=os.environ|dict(GET_REPETITIONS=str(repeat))
     cp=subprocess.run(['taskset','-c',mask(cli[:4]),str(p/'repeat'),str(port),str(pr.pid),'GET','4096','16','16','4096','4096',str(seed)],env=env,capture_output=True,text=True,check=True)
     z=list(map(int,cp.stdout.strip().split()[1:]));ops,wall,client,server,sp,sr,cp,cr,n,p50,p95,p99,p999=z
     assert ops==4096*repeat and n==ops//16
     add(f,dict(host=host,r=r+1,case='tcp-fixed-'+str(repeat),arm=a,pos=pos,seed=seed,qps=ops*1e9/wall,ops=ops,n=n,client_us=client/ops/1000,server_us=server/ops/1000,p99_us=p99/1000 if n>=1000 else None))
  for pos,a in enumerate(arms):
   x=run('prior-abi',['nazo' if a=='base' else 'bytes','getdel',4,8192,16384,2048,8,'uniform',881733+r,mask(native[:4]),0,'-',0],native[:4])
   assert x['oracle_passed'] and x['operations']==8192
   add(f,dict(host=host,r=r+1,case='pr-getdel-8192',arm=a,pos=pos,seed=881733+r,qps=8192e9/x['wall_ns'],ops=8192,cpu_us=x['cpu_ns']/8192000))
