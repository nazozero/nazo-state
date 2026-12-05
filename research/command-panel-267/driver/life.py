from support_life import *
cmds='GET SET DEL EXISTS GETDEL INCR SET_NX SET_XX SET_GET SETEX GETEX EXPIRE TTL PERSIST MGET MSET MIX80 MIX50'.split()
with open(host+'-life.jsonl','x',buffering=1) as f:
 for j,cmd in enumerate(cmds):
  for engine,mode in [('Nazo','write'),('Nazo','sync'),('Kevy','sync'),('Redis','sync'),('Valkey','sync')][::1 if (j+idx)%2==0 else -1]:
   seed=91321+idx;num=256
   row=dict(host=host,engine=engine,contract=mode,cmd=cmd,width=16384,total=num,seed=seed,r=idx+1)
   with tempfile.TemporaryDirectory(dir=p) as td:
    d=Path(td)
    try:
     def call(port,pr,env):
      z=subprocess.run(['taskset','-c',mask(cli),str(p/'meter-life'),*map(str,[port,pr.pid,cmd,16384,4,1,num,num,seed])],env=os.environ|env,capture_output=True,text=True,timeout=60)
      if z.returncode:raise ValueError(z.stderr[-250:])
      return z.stdout.strip().split()
     with serve(engine,4,d,ack=mode) as (port,pr,_):
      v=call(port,pr,{'FINAL_FENCE':'1'} if mode=='write' else {});assert v[0]=='OK' and int(v[1])==num
      row.update(qps=num*1e9/int(v[2]),client_cpu_us=int(v[3])/num/1000,server_cpu_us=int(v[4])/num/1000,server_pss_mib=int(v[5])/1024,p95_us=int(v[11])/1000)
      pr.kill();pr.wait()
     row.update(disk_bytes=sum(x.stat().st_blocks*512 for x in d.rglob('*') if x.is_file() and x.name!='run.log'))
     with serve(engine,4,d,ack=mode,reopen=True) as (port,pr,ms):
      t=time.perf_counter()
      while True:
       try:rpc(port,'GET',b'\0readiness');break
       except AssertionError as ex:
        if 'LOADING' not in str(ex) or time.perf_counter()-t>10:raise
        time.sleep(.001)
      row['ready_ms']=ms+1000*(time.perf_counter()-t)
      assert call(port,pr,{'AUDIT_ONLY':'1'})==['AUDITED',str(num)]
      row.update(status='OK',verified=num)
    except Exception as ex:row.update(status='FAILED',error=repr(ex))
    add(f,row)
