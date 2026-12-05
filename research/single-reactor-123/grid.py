from common261 import *
import shutil
commands='GET SET DEL EXISTS GETDEL INCR SET_NX SET_XX SET_GET SETEX GETEX EXPIRE TTL PERSIST MGET MSET'.split()
branches='GET_MISS SET_INSERT DEL_MISS EXISTS_MISS GETDEL_MISS SET_NX_FAIL SET_XX_MISS SET_GET_MISS GETEX_MISS GETEX_PERSIST EXPIRE_MISS TTL_MISS TTL_PERM PERSIST_PERM MGET_MIX'.split()
mixed=['MIX80','MIX50']
engines=list(progs)
# axes: CPU budget, callers, pipeline, value bytes, command count, populated address space
common=[('single',1,1,1,64,4096,4096),('multi',4,16,1,64,4096,4096)]
split=[[('onecore-many',1,16,1,64,4096,4096),('pipeline',4,16,16,64,4096,4096),('4K-pipeline',4,16,16,4096,4096,4096)],
       [('fourcore-one',4,1,1,64,4096,4096),('fourcall',4,4,1,64,4096,4096),('4K-P1',4,16,1,4096,4096,4096)]]
def bench(port,proc,cmd,profile,seed):
 label,cores,n,pi,w,ops,space=profile
 args=['taskset','-c',mask(cli[:min(4,n)]),str(p/'meter'),str(port),str(proc.pid),cmd,*map(str,(w,n,pi,ops,space,seed))]
 z=subprocess.run(args,capture_output=True,text=True,timeout=100 if cmd=='PRIME' else 40)
 if z.returncode:return dict(status='REPLY_OR_STATE_FAILED',error=(z.stderr or z.stdout).strip()[-260:])
 if cmd=='PRIME':
  assert z.stdout.strip()==f'PRIMED {space}';return dict(status='OK',verified=space)
 v=z.stdout.split();assert v[0]=='OK' and len(v)==14,v
 ops,wall,cc,sc,sp,sr,cp,cr,samples,p50,p95,p99,p999=map(int,v[1:]);assert ops==profile[5] and samples==ops//pi
 return dict(status='OK',ops=ops,qps=ops*1e9/wall,samples=samples,p50_us=p50/1000,p95_us=p95/1000,p99_us=p99/1000 if samples>=1000 else None,sample_p99_us=p99/1000,p999_us=p999/1000 if samples>=100000 else None,sample_p999_us=p999/1000,server_cpu_us=sc/ops/1000,client_cpu_us=cc/ops/1000,server_pss_mib=sp/1024,client_pss_mib=cp/1024,server_rss_mib=sr/1024,client_rss_mib=cr/1024,verified=ops)
def test_profile(out,profile,verbs,r,which,contract='Memory',prime=False):
 label,c,n,pi,w,ops,space=profile;seed=751291+r;number=sum(label.encode())
 ordered=[a for a in order(r,number) if a in which]
 for a in ordered:
  row=dict(host=host,r=r+1,profile=label,contract=contract,server_cores=c,callers=n,client_cores=min(n,4),pipeline=pi,width=w,total=ops,space=space,seed=seed,engine=a)
  try:
   with tempfile.TemporaryDirectory(dir=p) as td,serve(a,c,Path(td),ack=contract=='Sync/Always') as (port,pr,_):
    if prime:
     m=bench(port,pr,'PRIME',profile,seed);add(out,row|dict(cmd='PRIME')|m)
     if m['status']!='OK':raise ValueError('million-key prefill or readback failed')
    for cmd in verbs:
     try:m=bench(port,pr,cmd,profile,seed)
     except Exception as e:m=dict(status='DRIVER_FAILED',error=repr(e))
     add(out,row|dict(cmd=cmd)|m)
  except Exception as e:
   for cmd in verbs:add(out,row|dict(cmd=cmd,status='INSTANCE_FAILED',error=repr(e)))
if __name__=='__main__':
 stage=sys.argv[2]
 with open(host+'-'+stage+'.jsonl','x',buffering=1)as out:
  if stage=='core':
   for r in range(2):
    for cfg in common+split[idx]:test_profile(out,cfg,commands+mixed,r,engines)
    test_profile(out,('branches',4,4,1,64,2048,2048),branches,r,engines)
  elif stage=='scale':
   for cfg in [('16K',4,4,1,16384,1024,1024),('512K',4,4,1,524288,128,128),('million',4,16,1,64,4096,1048576)]:
    test_profile(out,cfg,commands+mixed,idx,engines,prime=cfg[0]=='million')
  elif stage=='durable':
   for cfg in [('sync-small',4,4,1,64,1024,1024),('sync-16K',4,4,1,16384,1024,1024)]:
    test_profile(out,cfg,commands+mixed,idx,['Nazo','Kevy','Redis','Valkey','KiviDB','KeyDB','Garnet','DiceDB'],'Sync/Always')
