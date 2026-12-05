from pathlib import Path
import sys,os,json,time,socket,subprocess,tempfile,contextlib,hashlib,itertools
p=Path.cwd(); host=sys.argv[1]; idx=['gb1','bfk'].index(host)
cpus=sorted(os.sched_getaffinity(0)); topo={c:(Path(f'/sys/devices/system/cpu/cpu{c}/topology/thread_siblings_list').read_text().strip()) for c in cpus}
def score(g):
 a,b=g
 return (len({topo[c] for c in a}&{topo[c] for c in b}),-min(len({topo[c] for c in a}),len({topo[c] for c in b})),a)
srv,cli=min([(list(a),sorted(set(cpus[:8])-set(a))) for a in itertools.combinations(cpus[:8],4)],key=score)
native=list(dict.fromkeys([next(c for c in cpus if topo[c]==v) for v in topo.values()]+cpus))
mask=lambda ids:','.join(map(str,ids))
progs={'Nazo':'affinity','Kevy':'kevy-v7.0.0-x86_64-unknown-linux-gnu/kevy','KiviDB':'kividb/kividb','Redis':'redis-server','Valkey':'valkey-server','KeyDB':'keydb-small','DiceDB':'dice-small','DragonflyDB':'dragonfly-x86_64','Garnet':'net10.0/GarnetServer'}
def identity():
 def sha(f):return hashlib.sha256((p/f).read_bytes()).hexdigest()
 sig={k:sha(v) for k,v in progs.items()}; ref=json.loads((p/'3q0-identity.json').read_text());assert all(sig[k]==v for k,v in ref['elf'].items())
 assert sig['Kevy']=='0e3ef5660d98bf715822abb73a380fcac1ecc4bd091fea74c47f1af0630fbf0b'
 for k,v in ref['client'].items():assert sha(k+'-meter')==v
 for l in (p/'native-sums.txt').read_text().splitlines():
  v,f=l.split();assert sha('nativebin/'+Path(f).name)==v
 (p/'identity.json').write_text(json.dumps(dict(host=host,elf=sig,srv=srv,cli=cli,native=native,topology=topo,quota=Path('/sys/fs/cgroup/cpu/cpu.cfs_quota_us').read_text().strip() if Path('/sys/fs/cgroup/cpu/cpu.cfs_quota_us').exists() else None,libc=os.confstr('CS_GNU_LIBC_VERSION')),indent=2))
def run(file,args,pins,env={},timeout=50):
 cp=subprocess.run(['taskset','-c',mask(pins),str(p/file),*map(str,args)],env=os.environ|env,capture_output=True,timeout=timeout)
 if cp.returncode:raise ValueError(str(cp.returncode)+' '+cp.stderr[-350:].decode(errors='replace'))
 return json.loads(cp.stdout.strip().splitlines()[-1])
def rpc(port,*args):
 with socket.create_connection(('127.0.0.1',port),1) as s:
  s.settimeout(30);a=[v if isinstance(v,bytes) else str(v).encode() for v in args];s.sendall(b'*%d\r\n'%len(a)+b''.join(b'$%d\r\n'%len(v)+v+b'\r\n' for v in a))
  f=s.makefile('rb');line=f.readline();assert line.endswith(b'\r\n') and not line.startswith(b'-'),line
  if line[:1]==b'$':
   n=int(line[1:]);return None if n==-1 else f.read(n+2)[:-2]
  return line[1:-2]
@contextlib.contextmanager
def serve(a,c,d,ack=False,reopen=False):
 with socket.socket() as s:s.bind(('127.0.0.1',0));port=s.getsockname()[1]
 env=os.environ.copy();b=str(c);pt=str(port);addr=['--bind','127.0.0.1','--port',pt];tmp=str(d)
 if a=='Nazo':args=['127.0.0.1:'+pt,'64']+([tmp+'/db','write' if ack=='write' else 'sync'] if ack else [])
 elif a=='Kevy':
  args=addr+['--threads',b,'--dir',tmp]
  if ack:
   cfg=d/'kevy.toml';cfg.write_text('[persistence]\naof = true\nappendfsync = "always"\n');args=['--config',str(cfg)]+args
  else:args+=['--no-aof']
 elif a=='KiviDB':args=addr+['--threads',b,'--dir',tmp]+(['--aof','--appendfsync','always','--aof-rewrite-percentage','0'] if ack else [])
 elif a=='DragonflyDB':args=['--bind=127.0.0.1','--port='+pt,'--proactor_threads='+b,'--force_epoll','--maxmemory=2gb','--dir='+tmp,'--dbfilename=','--snapshot_cron=']
 elif a=='Garnet':
  args=addr+['--memory','256m','--page','1m','--segment','64m','--index','16m'];env.update(DOTNET_ROOT=str(p/'runtime'),DOTNET_PROCESSOR_COUNT=b,DOTNET_SYSTEM_GLOBALIZATION_INVARIANT='1')
  if ack:args+=['--checkpointdir',tmp+'/ckpt','--device-type','RandomAccess','--storage-tier','--logdir',tmp+'/logs','--aof','--aof-commit-freq','0','--aof-commit-wait']+(['--recover'] if reopen else [])
 else:args=addr+['--save','','--appendonly','yes' if ack else 'no','--appendfsync','always','--auto-aof-rewrite-percentage','0','--dir',tmp,'--server-threads' if a=='KeyDB' else '--io-threads',b]
 with (d/'run.log').open('wb') as log:
  t=time.perf_counter();pr=subprocess.Popen(['taskset','-c',mask(srv[:c]),str(p/progs[a]),*args],cwd=d,env=env,stdout=log,stderr=log)
  try:
   while True:
    try:
     if rpc(port,'PING')==b'PONG':break
    except (OSError,AssertionError):pass
    if pr.poll()!=None or time.perf_counter()-t>12:raise ValueError('start: '+(d/'run.log').read_bytes()[-450:].decode(errors='replace'))
    time.sleep(.01)
   yield port,pr,(time.perf_counter()-t)*1000
  finally:
   if pr.poll()==None:pr.kill()
   pr.wait()
def order(r,j):
 a=list(progs);k=(idx*3+j)%len(a);a=a[k:]+a[:k];return a[::-1] if r%2 else a
def add(f,x):print(json.dumps(x,separators=(',',':')),file=f,flush=True)
if __name__=='__main__':
 identity()
 for a in progs:
  try:
   with tempfile.TemporaryDirectory(dir=p) as d,serve(a,4,Path(d)) as (port,pr,ms):print(a,round(ms),flush=True)
  except Exception as e:print(a,repr(e),flush=True)

