from common261 import *
cmds='GET SET DEL EXISTS GETDEL INCR SET_NX SET_XX SET_GET SETEX GETEX EXPIRE TTL PERSIST MGET MSET MIX80 MIX50'.split()
with open(host+'-np.jsonl','x',buffering=1) as f:
 for j,cmd in enumerate(cmds):
  for n,width in [(1,64),(4,16384)]:
   for kind in ['nazo-sync','kevy-sync','nazo-write','kevy-write'][::1 if (j+idx)%2==0 else -1]:
    row=dict(host=host,r=idx+1,engine=kind.split('-')[0],contract=kind.split('-')[1],cmd=cmd,callers=n,width=width,seed=333221+idx,total=256,profile='native-persistent')
    try:
     with tempfile.TemporaryDirectory(dir=p) as d:
      m=run('persist267',[kind,cmd,width,n,256,row['seed'],d],native[:n],timeout=25)
      row.update(m,status='OK',disk_bytes=sum(x.stat().st_blocks*512 for x in Path(d).rglob('*') if x.is_file()))
    except Exception as e:row.update(status='FAILED',error=repr(e))
    add(f,row)
