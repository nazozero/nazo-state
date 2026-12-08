"""Build applied real WAL + fixed probe, and alternate the four modes on a native host."""
import hashlib,json,os,pathlib,random,shutil,subprocess as sp,sys,tempfile
from pathlib import Path
src=Path(sys.argv[1]).resolve()
out=Path(sys.argv[2]).resolve()
here=Path(__file__).resolve().parent
exe='.exe' if os.name=='nt' else ''
shutil.copyfile(here/'ack.rs',src/'examples/compio_ack.rs')
shutil.copyfile(here.parents[1]/'wal/file_panel.rs',src/'examples/compio_wal.rs')
binary_dir=Path(os.environ.get('CARGO_TARGET_DIR',src/'target')).resolve()
bins=binary_dir/'release/examples'
sp.run(['cargo','build','--release','-p','nazo-state','--features','persistence','--example','compio_ack','--example','compio_wal','--target-dir',str(binary_dir)],cwd=src,check=True)
probe=bins/('compio_wal'+exe)
ack=bins/('compio_ack'+exe)
rng=random.Random(149150)
arms=(['native','inline-native','inline-driver','inline-full'] if os.environ.get('PANEL_INLINE')=='1' else ['native','owner-native','driver','full'])
def env(a):return {**os.environ,'NAZO_FILE_IO':a}
with out.open('w') as log, tempfile.TemporaryDirectory(dir=os.getenv('RUNNER_TEMP')) as tmp:
 def row(**x):print(json.dumps(x),file=log,flush=True)
 row(wal_sha256=hashlib.sha256(probe.read_bytes()).hexdigest(),ack_sha256=hashlib.sha256(ack.read_bytes()).hexdigest())
 root=Path(tmp)
 for a in arms:
  for mode in ('write','sync'):
   d=root/'crash'
   with sp.Popen([ack,mode,'write',d],env=env(a),stdin=sp.PIPE,stdout=sp.PIPE,text=True) as child:
    for i in range(32):
     line=child.stdout.readline().strip()
     if line!=f'ACK {i}':raise RuntimeError((a,mode,i,line))
     if i!=31:child.stdin.write('\n');child.stdin.flush()
    child.kill();child.wait()
   sp.run([ack,mode,'check',d],env=env(a),check=True)
   shutil.rmtree(d)
   row(arm=a,policy=mode,verified_ack=32,kill_and_reopen=True,checkpoint_append_reopen=True)
 for policy,n,size in [('write',1024,64),('write',1024,1024),('sync',256,64),('sync',512,1024),('sync',128,16384)]:
  rng.shuffle(arms)
  for block in range(8):
   offset=block//2
   order=arms[offset:]+arms[:offset]
   if block%2:order.reverse()
   for pos,arm in enumerate(order):
    d=root/'sample'
    r=sp.run([probe,d,'ordinary',policy,str(n),str(size)],capture_output=True,text=True,env=env(arm))
    if r.returncode!=0:raise RuntimeError((r.returncode,r.stderr))
    wall,p99,count,ticks=map(int,r.stdout.split())
    backend=sorted(set(l for l in r.stderr.splitlines() if l.startswith('file-owner')))
    row(arm=arm,component=backend,block=block,position=pos,policy=policy,n=count,size=size,wall_ns=wall,p99_ns=p99,process_ticks=ticks)
    shutil.rmtree(d)
