from grid import *
with open(host+'-hot.jsonl','x',buffering=1) as f:
 for a in ['base','new'][::1 if idx==0 else -1]:
  progs['Nazo']=a+'-server'
  with tempfile.TemporaryDirectory(dir=p) as td,serve("Nazo",4,Path(td)) as (port,proc,_):
   for cmd in commands+mixed:
    row=dict(host=host,r=idx+1,engine=a,cmd=cmd,profile='shared-hot',contract='Memory',server_cores=4,callers=16,width=64,pipeline=1,total=8192,space=4 if cmd in ('MGET','MSET') else 1,seed=8866+idx)
    try:
     z=subprocess.run(['taskset','-c',mask(cli),str(p/'hot'),str(port),str(proc.pid),cmd,str(row['seed'])],capture_output=True,text=True,timeout=20)
     if z.returncode:raise ValueError(z.stderr[-250:])
     v=z.stdout.split();assert v[0]=='OK';ops,wall,cc,sc,sp,sr,cp,cr,ns,p50,p95,p99,p999=map(int,v[1:])
     row.update(status='OK',qps=ops*1e9/wall,server_cpu_us=sc/1000/ops,client_cpu_us=cc/1000/ops,server_pss_mib=sp/1024,client_pss_mib=cp/1024,server_rss_mib=sr/1024,client_rss_mib=cr/1024,p50_us=p50/1000,p95_us=p95/1000,p99_us=p99/1000,samples=ns,ops=ops)
    except Exception as e:row.update(status='REPLY_OR_STATE_FAILED',error=repr(e))
    add(f,row)
