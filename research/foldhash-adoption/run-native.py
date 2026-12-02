"""Fixed work, six balanced independent seeds, all bad outcomes retained. #93 measurement contract."""
import argparse,fcntl,json,os,subprocess,hashlib,time
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('out',type=Path);p.add_argument('--panel',default='core');p.add_argument('--rounds',type=int,default=6);p.add_argument('--exe',type=Path);a=p.parse_args()
here=Path(__file__).resolve().parent;exe=a.exe or here/'harness/target/release/hash-adoption'
a.out.mkdir(parents=True,exist_ok=False)
lock=open('/tmp/nazo-phase2-93.lock','w');fcntl.flock(lock,fcntl.LOCK_EX)
cpus=sorted(os.sched_getaffinity(0));os.sched_setaffinity(0,{cpus[-1]})
def read(p):
 try:return Path(p).read_text()
 except OSError:return None
env={'uname':list(os.uname()),'cpus':cpus,'cpuinfo':read('/proc/cpuinfo'),'quota':read('/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_quota_us'),'period':read('/sys/fs/cgroup/cpu,cpuacct/cpu.cfs_period_us'),'elf_sha256':hashlib.sha256(exe.read_bytes()).hexdigest(),'rustc':subprocess.check_output(['rustc','-Vv'],text=True),'lock_sha256':hashlib.sha256((here/'harness/Cargo.lock').read_bytes()).hexdigest()}
(a.out/'environment.json').write_text(json.dumps(env,indent=2))
cells=[(kind,w,4,65536,64) for kind in ['u64','string','bytes','composite','stream','prefix'] for w in ['read','mixed50']]
cells += [('bytes',w,t,n,size) for w,t,n,size in [('read',1,8192,64),('read',4,8192,64),('read',1,65536,64),('miss',4,65536,64),('mixed80',4,65536,64),('write',4,8192,4096),('mixed80',4,8192,4096),('hot',4,65536,64),('ttl',4,8192,64),('take',4,8192,64),('multi2',4,8192,64)]]
if a.panel=='confirm':cells=[('bytes',w,4,65536,64) for w in ['read','mixed50','hot']]+[('stream','read',4,65536,64),('prefix','read',4,65536,64)]
if a.panel=='alloc':cells=[('bytes',w,4,8192,64)for w in ['read','mixed50','write','ttl','take','multi2']]+[('composite','mixed50',4,8192,64)]
(a.out/'plan.json').write_text(json.dumps({'cells':cells,'rounds':a.rounds,'per_thread_speed':1048576,'per_thread_tail':131072,'order':'cyclic + reversal, six independent seeds; std/fold/kevy one ELF','scope':'Memory only; generic native comparison limited to std/fold; official Kevy for bytes'},indent=2))
with (a.out/'rows.jsonl').open('w',buffering=1)as out:
 for ci,(kind,w,t,n,size)in enumerate(cells):
  arms=['std','fold','kevy'] if kind=='bytes' else ['std','fold']
  # multi2 official Kevy takes all shards, kept as an API comparison, not hash-only causality.
  if a.panel=='alloc':modes=['speed']
  else:modes=['speed','latency']
  for mode in modes:
   for r in range(a.rounds):
    order=arms[r%len(arms):]+arms[:r%len(arms)]
    if r>=len(arms):order=list(reversed(order))
    for arm in order:
     ops=131072 if mode=='latency' else 1048576
     if w in ['multi2','take','ttl'] or size==4096:ops=131072 if mode=='latency' else 262144
     if a.panel=='alloc':ops=32768
     cmd=[str(exe),arm,kind,w,str(n),str(t),str(ops),str(size),mode,str(970001+r*7121),','.join(map(str,cpus[:t+1]))]
     before=read('/sys/fs/cgroup/cpu,cpuacct/cpu.stat');start=time.time();x=subprocess.run(cmd,text=True,capture_output=True,timeout=180)
     row={'cell':ci,'round':r,'command':cmd,'mode':mode,'arm':arm,'exit':x.returncode,'elapsed_s':time.time()-start,'cgroup_before':before,'cgroup_after':read('/sys/fs/cgroup/cpu,cpuacct/cpu.stat'),'stderr':x.stderr}
     if x.returncode==0:row['result']=json.loads(x.stdout)
     else:row['stdout']=x.stdout
     out.write(json.dumps(row)+'\n')
     if x.returncode:raise RuntimeError(row)
  print('completed',ci,kind,w,t,n,size,flush=True)
