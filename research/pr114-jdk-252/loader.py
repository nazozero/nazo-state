import hashlib,os,subprocess,sys,json
from pathlib import Path
d=Path('/tmp/nazo252');rt=d/'rt'
apps={'/tmp/nazo-adopt248/affinity','/tmp/nazo250/frozen/nazo-state-server','/tmp/nazo-parallel-r/paced','/tmp/nazo-main-scale/scale','/tmp/nazo250/frozen/generic','/tmp/nazo-competition249/nativebin/generic'}
loader=str(rt/'ld-linux-x86-64.so.2'); prefix=[loader,'--library-path',str(rt)]
def sha(p):return hashlib.sha256(Path(p).read_bytes()).hexdigest()
ident={str(p):sha(p) for p in rt.iterdir()}
for exe in apps:
 dep=subprocess.check_output([loader,'--library-path',str(rt),'--list',exe],text=True)
 assert all(str(rt) in l for l in dep.splitlines() if '=>' in l),dep
(d/'runtime.json').write_text(json.dumps(ident,indent=2))
real=subprocess.Popen
class Launch(real):
 def __init__(self,args,*a,**kw):
  if isinstance(args,(list,tuple)):
   where=[i for i,x in enumerate(args) if os.fspath(x) in apps]
   if where:
    i,=where;args=list(args[:i])+prefix+list(args[i:])
  super().__init__(args,*a,**kw)
subprocess.Popen=Launch
def mapped(proc,target):
 lines=Path(f'/proc/{proc.pid}/maps').read_text().splitlines()
 return (Path(f'/proc/{proc.pid}/exe').resolve()==Path(loader)
   and any(l.endswith(' '+str(target)) and 'r-xp' in l for l in lines)
   and any(l.endswith(' '+str(rt/'libc.so.6')) for l in lines))
src=(d/'jdk.py').read_text()
needle="Path(f'/proc/{proc.pid}/exe').resolve()==programs[arm]"
assert src.count(needle)==1
exec(compile(src.replace(needle,'mapped(proc,programs[arm])'),'jdk.py','exec'))

