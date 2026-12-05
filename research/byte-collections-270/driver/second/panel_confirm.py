from grid import *
# Frozen before either arm is measured. Each host inverts AB/BA at equal seed and work.
arms=['base','new']
append=add
def record(f,x):
 append(f,x)
def run_tcp(f):
 profiles=[('tail',4,16,1,64,131072,131072),('single',1,1,1,64,4096,4096),('multi',4,16,1,64,4096,4096),
 ('onecore-many',1,16,1,64,4096,4096),('fourcore-one',4,1,1,64,4096,4096),('4K-P1',4,16,1,4096,4096,4096),
 ('pipeline',4,16,16,64,4096,4096),('4K-pipeline',4,16,16,4096,4096,4096),('16K',4,4,1,16384,1024,1024),
 ('512K',4,4,1,524288,128,128),('million',4,16,1,64,4096,1048576),('branches',4,4,1,64,2048,2048)]
 for r in range(2,3):
  for j,cfg in enumerate(profiles):
   label,cores,n,pi,w,op,space=cfg
   for arm in arms[::1 if (r+j+idx)%2==0 else -1]:
    progs['Nazo']=arm+'-server'
    with tempfile.TemporaryDirectory(dir=p) as td,serve('Nazo',cores,Path(td)) as (port,proc,_):
     for c in ((['PRIME'] if label=='million' else [])+(branches if label=='branches' else commands+mixed)):
      v=bench(port,proc,c,cfg,751291+r)
      record(f,dict(host=host,r=r+1,seed=751291+r,arm=arm,panel='tcp',profile=label,cmd=c,cores=cores,n=n,pipe=pi,width=w,space=space)|v)
def run_emb(f):
 cmds=dict(GET='owned',SET='replace',DEL='delete',EXISTS='exists',GETDEL='getdel',INCR='incr',SET_NX='nx_miss',SET_XX='xx',SET_GET='rmw',SETEX='ttlset',GETEX='getex',EXPIRE='renew',TTL='ttl',PERSIST='persist',MGET='mget4',MSET='batch4',MIX80='mix20',MIX50='mix50')
 for r in range(2,3):
  for n,w,keys,dist,shards in [(1,64,8192,'uniform',0),(4,64,8192,'uniform',0),(4,4096,8192,'uniform',0),(8,64,65536,'uniform',0),(4,16384,1024,'uniform',0),(4,64,8192,'zipf',0),(4,64,8192,'uniform',64)]:
   for j,(c,work) in enumerate(cmds.items()):
    for arm in arms[::1 if (r+j+idx)%2==0 else -1]:
     num=min(32768,keys) if work in ('delete','getdel','nx_miss','persist') else (16384 if w>=4096 else 65536)
     x=dict(host=host,r=r+1,seed=881733+r,arm=arm,panel='embedded',profile=dist+('-fixed64' if shards else '-default'),cmd=c,cores=n,n=n,pipe=0,width=w,space=keys)
     try:
      m=run('abi',['nazo' if arm=='base' else 'bytes',work,n,keys,w,num//n,8,dist,x['seed'],mask(native[:n]),shards,'-',0],native[:n]);assert m['operations']==num and m['oracle_passed']
      a=m['api'];x.update(status='OK',ops=num,qps=num*1e9/m['wall_ns'],cpu_us=m['cpu_ns']/num/1000,pss_mib=m['memory_after']['pss_kib']/1024,rss_mib=m['memory_after']['rss_kib']/1024,p50_us=a['p50']/1000,p95_us=a['p95']/1000,p99_us=a['p99']/1000 if a['samples']>=1000 else None,samples=a['samples'],verified=m['oracle_keys'])
     except Exception as e:x.update(status='FAILED',error=repr(e))
     record(f,x)
with open(host+'-'+sys.argv[2]+'-confirm.jsonl','x',buffering=1) as f:
 (run_tcp if sys.argv[2]=='tcp' else run_emb)(f)
