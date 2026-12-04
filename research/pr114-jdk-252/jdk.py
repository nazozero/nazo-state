import sys,os,json,subprocess,ast
from pathlib import Path
from contextlib import contextmanager
from tempfile import TemporaryDirectory
sys.path[:0]=['/tmp/nazo252','/tmp/nazo-main-memory-perf']
import suite,extra
from setup_run import host,idx,servers,clients,mask,digest
d=Path('/tmp/nazo252')
want={"6fc641ffffa6f88bff4a98a7b2fe5c7aed86d4109dd9f740659afb649e6c6ff7":"/tmp/nazo-adopt248/affinity","5c5e745dab5295189f21debaf3e6654853564cdc2efc7e3b5143ac6467f96507":"/tmp/nazo250/frozen/nazo-state-server","6e94d728cfd411b8931f7b95bb295e4a8ac2a0f9f4625a7d9a4c8a06a876028c":"/tmp/nazo250/frozen/generic","1cc62a3103b9a864c8dcea0994773645a23132ad8d738ac2601d49ac1adba8d6":"/tmp/nazo-competition249/nativebin/generic","19aebbd7ff4da6dc017b24a7f20f450f208c8c02bd2eeb67514df70a42448a89":"/tmp/nazo-parallel-r/paced","229363a1bbca11d6e99bd39883e8807df0ea2804d371e7e0c2fe3e1ff2bb57a4":"/tmp/nazo-main-scale/scale"}
assert all(digest(p)==h for h,p in want.items())
def topo(i):
 p=Path('/sys/devices/system/cpu/cpu'+str(i)+'/topology')
 return [(p/k).read_text().strip() for k in ('physical_package_id','core_id','thread_siblings_list')]
cpu=sorted(os.sched_getaffinity(0));assert set(servers+clients)<=set(cpu)
identity=dict(host=host,allowed=cpu,servers=servers,clients=clients,topology={i:topo(i) for i in servers+clients},kernel=os.uname().release,elf=want,cpuquota={p.name:p.read_text().strip() for p in Path('/sys/fs/cgroup/cpu').glob('cpu.cfs_*us')},filesystem=subprocess.check_output(['df','-T','/tmp'],text=True))
(d/'identity.json').write_text(json.dumps(identity,indent=2))
programs=dict(Base=Path('/tmp/nazo-adopt248/affinity'),Fast=Path('/tmp/nazo250/frozen/nazo-state-server'))
@contextmanager
def mem(arm,n):
 suite.exes['Nazo']=programs[arm]
 with suite.serve('Nazo',n) as (port,proc):
  assert Path(f'/proc/{proc.pid}/exe').resolve()==programs[arm]
  assert all(os.sched_getaffinity(int(t.name))<=set(servers[:n]) for t in Path(f'/proc/{proc.pid}/task').iterdir())
  yield port,proc
src=Path('/tmp/nazo-main-scale/matrix.py').read_text()
f=next(i for i in ast.parse(src).body if getattr(i,'name','')=='drive')
local=dict(p=Path('/tmp/nazo-main-scale'),os=os,subprocess=subprocess,json=json,clients=clients,mask=mask)
exec(ast.get_source_segment(src,f),local);drive=local['drive']
os.sched_setaffinity(0,set(clients))
src=Path('/tmp/nazo251/trial.py').read_text()
exec(compile(src[src.index('def sched(pid):'):],'original-trial-body','exec'))

