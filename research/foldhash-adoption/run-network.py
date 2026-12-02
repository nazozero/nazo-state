"""Same generated service ELF; baseline #93 client and fixed workload/oracle unchanged."""
import fcntl,gzip,hashlib,json,os,socket,subprocess,tempfile,time
from pathlib import Path
here=Path(__file__).resolve().parent;out=Path('/root/hash96-network-b');out.mkdir(exist_ok=False)
lock=open('/tmp/nazo-phase2-93.lock','w');fcntl.flock(lock,fcntl.LOCK_EX)
cpus=sorted(os.sched_getaffinity(0));os.sched_setaffinity(0,{cpus[-1]})
server=here/'service/target/release/hash-research-server';client=Path('/root/phase2-93/research/phase2/harness/target/release/phase2-interface')
sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
cells=[('read',4,8192,64),('miss',4,8192,64),('mix20',4,8192,64),('mix50',4,8192,64),('pipe_get32',4,8192,4096),('read',1,8192,64)]
(out/'plan.json').write_text(json.dumps({'cells':cells,'rounds':6,'server_sha256':sha(server),'client_sha256':sha(client),'cpus':cpus,'client_source_commit':'c5cf16b6aa1ae3959829f1d9129e2046ac71b90d','server_base':'1be418ac11b1df90e8291968b74f0a56ea16e70f','order':'AB/BA balanced; no active batching delay'},indent=2))
with gzip.open(out/'raw.jsonl.gz','wt')as raw,(out/'rows.jsonl').open('w',buffering=1)as rows:
 for ci,(work,t,n,size)in enumerate(cells):
  for mode in ['speed','latency']:
   for r in range(6):
    for arm in (['std','fold'] if r%2==0 else ['fold','std']):
     with tempfile.TemporaryDirectory()as d:
      sk=socket.socket();sk.bind(('127.0.0.1',0));port=sk.getsockname()[1];sk.close()
      cmd=['taskset','-c',str(cpus[4]),str(server),f'127.0.0.1:{port}','128'];env=os.environ|{'HASH_RESEARCH':arm}
      with open(Path(d)/'server.log','w')as log:
       p=subprocess.Popen(cmd,env=env,stdout=log,stderr=subprocess.STDOUT)
       try:
        for _ in range(200):
         try:
          with socket.create_connection(('127.0.0.1',port),.05):break
         except OSError:time.sleep(.01)
        total=524288 if mode=='speed' else 131072
        if work=='pipe_get32':total=32768 if mode=='speed' else 131072
        args=[str(client),'nazo-wire',work,str(t),str(n),str(size),str(total//t),'0'if mode=='speed'else'1','uniform',str(970001+7121*r),','.join(map(str,cpus[:t])),'64',f'127.0.0.1:{port}',str(p.pid)]
        x=subprocess.run(args,text=True,capture_output=True,timeout=180)
        row={'cell':ci,'round':r,'arm':arm,'mode':mode,'launch':cmd,'command':args,'exit':x.returncode,'stderr':x.stderr}
        if not x.returncode:row['result']=json.loads(x.stdout);assert row['result']['oracle_passed']
        raw.write(json.dumps(row)+'\n');raw.flush()
        if 'result'in row:
         for k in ['api','request']:row['result'][k].pop('bins',None)
        rows.write(json.dumps(row)+'\n')
        if x.returncode:raise RuntimeError(row)
       finally:p.terminate();p.wait(timeout=10)
  print('completed',ci,work,t,size,flush=True)
