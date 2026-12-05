from common261 import *
cmds=dict(GET='owned',SET='replace',DEL='delete',EXISTS='exists',GETDEL='getdel',INCR='incr',SET_NX='nx_miss',SET_XX='xx',SET_GET='rmw',SETEX='ttlset',GETEX='getex',EXPIRE='renew',TTL='ttl',PERSIST='persist',MGET='mget4',MSET='batch4',MIX80='mix20',MIX50='mix50')
with open(host+'-native.jsonl','x',buffering=1) as f:
 for r in range(2):
  for n,w,keys,dist in [(1,64,8192,'uniform'),(4,64,8192,'uniform'),(4,4096,8192,'uniform'),(8,64,65536,'uniform'),(4,16384,1024,'uniform'),(4,64,8192,'zipf')]:
   for j,(cmd,work) in enumerate(cmds.items()):
    arms=['nazo','kevy'];arms=arms[::-1] if (j+r+idx)%2 else arms
    for a in arms:
     # Finite mutations visit keys once; both arms use the same schedule.
     total=min(32768,keys) if work in ('delete','getdel','nx_miss','persist') else (16384 if w>=4096 else 65536)
     args=[a,work,n,keys,w,total//n,8,dist,881733+r,mask(native[:n]),64,'-',0]
     row=dict(host=host,r=r+1,n=n,width=w,keys=keys,distribution=dist,cmd=cmd,engine=a,seed=881733+r,total=total)
     try:
      m=run('iface267',args,native[:n],timeout=45);assert m['oracle_passed'] and m['operations']==total
      q=m['api'];add(f,row|dict(status='OK',qps=total*1e9/m['wall_ns'],cpu_us=m['cpu_ns']/1000/total,pss_mib=m['memory_after']['pss_kib']/1024,rss_mib=m['memory_after']['rss_kib']/1024,p50_us=q['p50']/1000,p95_us=q['p95']/1000,p99_us=q['p99']/1000 if q['samples']>=1000 else None,samples=q['samples'],checked=m['oracle_keys']))
     except Exception as e:add(f,row|dict(status='FAILED',error=str(e)[-400:]))
