#!/usr/bin/env python3
"""No per-operation clocks: same Memory API path, one service thread in both ELF files."""
import argparse,fcntl,json,os,time
from pathlib import Path
import perf81 as p
r=p.r
q=argparse.ArgumentParser()
for k in ['baseline','candidate','output']:q.add_argument('--'+k,type=Path,required=True)
q.add_argument('--core',type=int,required=True);q.add_argument('--client',type=int,required=True)
a=q.parse_args();os.sched_setaffinity(0,{a.client});n=1048576
with open(r.LOCK,'a') as lock,a.output.open('x') as out:
 fcntl.flock(lock,fcntl.LOCK_EX)
 for rep in range(3):
  for arm in (('baseline','candidate') if rep%2==0 else ('candidate','baseline')):
   with r.server('nazo',getattr(a,arm),a.core,sync=False) as (addr,proc),r.connection(addr) as c:
    assert len(list(Path(f'/proc/{proc.pid}/task').iterdir()))==1
    assert r.command(c,b'SET',b'key',b'v'*64)==b'+OK\r\n'
    payload=r.frame(b'GET',b'key')*64;s0=p.cpu(proc.pid);c0=time.process_time_ns();start=time.monotonic_ns()
    for _ in range(n//64):
     c[0].sendall(payload)
     for _ in range(64):assert r.read(c[1])==b'v'*64
    wall=time.monotonic_ns()-start;sc=p.cpu(proc.pid)-s0;cc=time.process_time_ns()-c0
    row=dict(panel='memory_path',rep=rep,arm=arm,commands=n,throughput=n*1e9/wall,server_cpu_ns_op=sc/n,
      client_cpu_ns_op=cc/n,total_cpu_ns_op=(sc+cc)/n,server_cores=sc/wall,server_kib=r.resources(proc.pid),
      client_kib=r.resources(os.getpid()),threads=1,correct=True,errors=0)
    print(json.dumps(row),file=out,flush=True)
print('memory path controls complete')
