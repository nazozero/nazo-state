import sys,os,shutil,subprocess,tempfile,json
from pathlib import Path
p=Path.cwd()
def ctl(arm,fn):
 with tempfile.TemporaryDirectory(dir=p) as td:
  w=Path(td);d=w/'db'
  def args(cmd,*extra):return [str(p/'full/txn266'),cmd,str(d),*map(str,extra)]
  def run(cmd,*extra,ok=True):
   z=subprocess.run(args(cmd,*extra),capture_output=True,timeout=25);assert (z.returncode==0)==ok,(arm,fn,cmd,z.stderr[-300:]);return set(map(int,z.stdout.split()))
  if fn=='crash':
   child=subprocess.Popen(args('crash'),stdout=subprocess.PIPE,stderr=subprocess.PIPE)
   ack=set()
   try:
    while len(ack)<48:
     line=child.stdout.readline().split();assert len(line)==2;ack.add(int(line[1]))
   finally:child.kill();out,err=child.communicate(timeout=10)
   for l in out.splitlines():
    if l.startswith(b'ACK '):ack.add(int(l.split()[1]))
   recovered=run('read',max(ack)+17);assert ack<=recovered
  elif fn in ('EIO-data','ENOSPC-proof','ENOSPC-shadow'):
   env=dict(os.environ,SWITCH=str(w/'switch'),SUFFIX='.'+fn.split('-')[1]);argv=args('error');env['LD_PRELOAD']=str(p/'full/fault.so');env.update({'SPACE':'1'} if 'ENOSPC' in fn else {})
   z=subprocess.run(argv,env=env,capture_output=True,timeout=15);assert z.returncode==0,z.stderr
   recovered=run('read',3);assert 0 in recovered and 2 not in recovered
  else:
   run('fill');expected=set(range(48));assert run('read',48)==expected
   if fn=='handoff':run('mutate');assert run('read',48)==expected
   elif fn=='rollback':
    f=max(d.glob('*.data'),key=lambda f:f.stat().st_size);f.write_bytes(b'')
    if arm=='duo':assert run('read',48)==expected;assert f.stat().st_size>0
    else:run('read',48,ok=False)
   elif fn=='crc':
    f=max(d.glob('*.data'),key=lambda f:f.stat().st_size);b=bytearray(f.read_bytes());b[120]^=1;f.write_bytes(b);run('read',48,ok=False)
   elif fn=='unconfirmed-gap':
    if arm=='duo':return
    # With no durable proof, only the prefix before a missing ticket can survive.
    for f in d.glob('*.proof'):f.write_bytes(b'')
    files=[f for f in d.glob('*.data') if f.stat().st_size];f=min(files,key=lambda f:int.from_bytes(f.read_bytes()[8:16],'little'));f.write_bytes(b'')
    assert not run('read',48);run('fill');assert run('read',48)==expected
   elif fn=='generation':
    old={x.name:x.read_bytes() for x in d.glob('*.data')};run('mutate')
    cur=next(x for x in d.glob('*.data') if x.stat().st_size>0);suffix=cur.name.split('-')[-1];stale=next(v for k,v in old.items() if k.endswith('-'+suffix) and v)
    cur.write_bytes(stale);run('read',48,ok=False)
for a in sys.argv[1:]:
 for test in ['handoff','crash','crc','rollback','generation','EIO-data',('ENOSPC-shadow' if a=='duo' else 'ENOSPC-proof')]+([] if a=='duo' else ['unconfirmed-gap']):
  try:ctl(a,test);print(json.dumps(dict(arm=a,test=test,passed=True)),flush=True)
  except Exception as e:print(json.dumps(dict(arm=a,test=test,passed=False,error=str(e))),flush=True)
