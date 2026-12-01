#!/usr/bin/env python3
"""Supplement steady timing with startup/setup/verification/termination CPU."""
import argparse,fcntl,json,os,resource,time
from pathlib import Path
import perf81 as p
q=argparse.ArgumentParser()
for k in ['baseline','candidate','output']:q.add_argument('--'+k,type=Path,required=True)
for k in ['core','client','writer']:q.add_argument('--'+k,type=int,required=True)
a=q.parse_args();a.commands=4096;a.preload=None;os.sched_setaffinity(0,{a.client})
def child_ns():
    r=resource.getrusage(resource.RUSAGE_CHILDREN)
    return round((r.ru_utime+r.ru_stime)*1e9)
with open(p.r.LOCK,'a') as lock,a.output.open('x') as out:
 fcntl.flock(lock,fcntl.LOCK_EX)
 for rep in range(3):
  for arm in (('baseline','candidate') if rep%2==0 else ('candidate','baseline')):
   c0=time.process_time_ns();s0=child_ns();start=time.monotonic_ns()
   row=p.batch(a,arm,'same',rep)
   wall=time.monotonic_ns()-start;sc=child_ns()-s0;cc=time.process_time_ns()-c0
   row.update(panel='full_lifecycle',lifecycle_wall_ns=wall,full_server_cpu_ns_op=sc/a.commands,
     full_client_cpu_ns_op=cc/a.commands,full_total_cpu_ns_op=(sc+cc)/a.commands,
     lifecycle='new process, directory/WAL creation, startup PING, work, validation, teardown and wait; all process CPU counted; excludes TCP TIME_WAIT wall duration')
   print(json.dumps(row),file=out,flush=True)
print('lifecycle controls complete')
