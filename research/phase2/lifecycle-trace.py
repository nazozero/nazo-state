import fcntl,gzip,json,os,subprocess,tempfile
from pathlib import Path
from run import ROOT,HERE,sha
cpus=sorted(os.sched_getaffinity(0));os.sched_setaffinity(0,{cpus[-1]})
out=Path('/root/phase2-lifecycle-trace');out.mkdir(exist_ok=False)
lock=open('/tmp/nazo-phase2-93.lock','w');fcntl.flock(lock,fcntl.LOCK_EX)
exe=HERE/'harness/target/release/phase2-native-diagnostic'
with (out/'receipts.jsonl').open('x',buffering=1) as log:
 for place in ['main','worker']:
  env=dict(os.environ)
  if place=='worker':env['PHASE2_WORKER_SEED']='1'
  cmd=[str(exe),'nazo','memory','throughput','record','take','4','131072','32768','256','78191','/tmp/unused',','.join(map(str,cpus))]
  path=out/(place+'.trace')
  r=subprocess.run(['strace','-f','-k','-e','trace=futex','-o',str(path),*cmd],env=env,capture_output=True,text=True,timeout=180)
  row={'placement':place,'elf':sha(exe),'command':cmd,'exit':r.returncode,'stderr':r.stderr[-1000:]}
  if r.returncode==0:row['result']=json.loads(r.stdout)
  log.write(json.dumps(row)+'\n')
  if r.returncode:break
  import collections
  counts=collections.Counter();examples=[];block=[]
  for line in path.read_text().splitlines():
   if '> ' not in line:
    if block:
     key='free' if any('free' in x for x in block) else 'other'
     counts[key]+=1
     if key=='free' and len(examples)<3:examples.append(block[:22])
    block=[line]
   else:block.append(line)
  (out/(place+'-summary.json')).write_text(json.dumps({'stack_groups':counts,'examples':examples},indent=2))
  with path.open('rb') as src,gzip.open(str(path)+'.gz','wb') as dst:
   import shutil;shutil.copyfileobj(src,dst)
  path.unlink()
# Complete lifecycle syscall control: setup + workload + final barrier + clean reopen.
probe=ROOT/'target/release/examples/reliability_probe'
for mode in ['memory','write','sync']:
 with tempfile.TemporaryDirectory(dir=out) as tmp:
  cmd=['taskset','-c',','.join(map(str,cpus[:4])),str(probe),mode,'write','throughput','4','4096','4096','78191','1','no',str(Path(tmp)/'db')]
  r=subprocess.run(['strace','-f','-c','-o',str(out/(mode+'-syscalls.txt')),*cmd],capture_output=True,text=True,timeout=180)
  (out/(mode+'-receipt.json')).write_text(json.dumps({'elf':sha(probe),'command':cmd,'exit':r.returncode,'stdout':r.stdout,'stderr':r.stderr[-1000:]}))
