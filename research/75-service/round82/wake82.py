#!/usr/bin/env python3
import argparse,fcntl,json,os,sys,tempfile,threading
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent.parent/'round81'))
import perf81 as p
r=p.r
q=argparse.ArgumentParser()
for k in ['binary','preload','output']:q.add_argument('--'+k,type=Path,required=True)
for k in ['core','client']:q.add_argument('--'+k,type=int,required=True)
a=q.parse_args();os.sched_setaffinity(0,{a.client})
with open(r.LOCK,'a') as lock,a.output.open('x') as out:
 fcntl.flock(lock,fcntl.LOCK_EX)
 for mode in ['lane','quiet']:
  for faults in [False,True]:
   with tempfile.TemporaryDirectory() as tmp:
    log=Path(tmp)/'eintr'
    env=os.environ|dict(NAZO82_QUIET='1' if mode=='quiet' else '0')
    if faults:env.update(LD_PRELOAD=str(a.preload),NAZO82_EINTR_LOG=str(log))
    with r.server('nazo',a.binary,a.core,512,sync=True,env=env) as (addr,proc):
     errors=[];barrier=threading.Barrier(6)
     def worker(read):
      try:
       with r.connection(addr) as c:
        barrier.wait()
        cmd=r.frame(b'GET',b'cold') if read else r.frame(b'EXISTS',b'missing',b'missing')
        for _ in range(256):
         c[0].sendall(cmd*64)
         for _ in range(64):assert r.read(c[1])==(None if read else 0)
      except BaseException as e:errors.append(repr(e));barrier.abort()
     threads=[threading.Thread(target=worker,args=(i==4,)) for i in range(5)]
     for t in threads:t.start()
     barrier.wait()
     for t in threads:t.join(30);assert not t.is_alive(),'wake lost or stalled'
     assert not errors,errors
     injections=log.stat().st_size if log.exists() else 0
     assert not faults or injections>0
    print(json.dumps(dict(mode=mode,faults=faults,lane_commands=65536,cold_reads=16384,eintr=injections,correct=True)),file=out,flush=True)
print('wake/ownership stress passed')

