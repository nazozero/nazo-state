#!/usr/bin/env python3
"""Fixed arrival trace and completed-work qualification; no extrapolated CPU attribution."""
import argparse,fcntl,hashlib,json,multiprocessing as mp,os,resource,select,signal,socket,sys,tempfile,time
from collections import deque
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent.parent/'round81'))
import perf81 as p
import cost81 as c
r=p.r

def writer(addr,core,epoch,seconds,n,result):
 os.sched_setaffinity(0,{core});before=time.process_time_ns();lat=[];late=[]
 with r.connection(addr) as conn:
  for i in range(n):
   due=epoch+(i+.5)*seconds/n;time.sleep(max(0,due-time.monotonic()))
   start=time.monotonic_ns();late.append(start-int(due*1e9))
   assert r.command(conn,b'INCR',b'busy')==i+1
   lat.append(time.monotonic_ns()-start)
 result.send(dict(commands=n,cpu_ns=time.process_time_ns()-before,tcp_ns=r.distribution(lat),generator_ns=r.distribution(late)))
 result.close()

def reader(addr,epoch,n,rate,burst):
 expected=b'$64\r\n'+b'v'*64+b'\r\n';request=r.frame(b'GET',b'victim')*burst
 pending=deque();rx=bytearray();samples=[];i=drop=0;peak=0;send_calls=recv_calls=0
 start=int(epoch*1e9)
 with socket.create_connection(addr,10) as s:
  s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1);s.setblocking(False)
  while i<n or pending:
   now=time.monotonic_ns();assert now<start+int((n/rate+20)*1e9),'drain timeout'
   while i<n and now>=start+i*1000000000//rate:
    due=start+i*1000000000//rate;i+=burst
    if len(pending)+burst>128:drop+=burst;continue
    try:sent=s.send(request)
    except BlockingIOError:drop+=burst;continue
    assert sent==len(request),'partial small bounded request';send_calls+=1
    stamp=time.monotonic_ns();pending.extend([(due,stamp)]*burst);peak=max(peak,len(pending))
   wait=max(0,min(.005,(start+i*1000000000//rate-time.monotonic_ns())/1e9)) if i<n else .005
   if select.select([s],[],[],wait)[0]:
    part=s.recv(65536);assert part;recv_calls+=1;rx.extend(part);done=time.monotonic_ns()
    while len(rx)>=len(expected):
     assert rx[:len(expected)]==expected;del rx[:len(expected)]
     due,sent=pending.popleft();samples.append((due,sent,done))
  assert not rx and len(samples)+drop==n
 return dict(offered=n,completed=len(samples),refused=drop,pending_peak=peak,client_sends=send_calls,client_recvs=recv_calls,
  generator_ns=r.distribution([b-a for a,b,c in samples]),tcp_ns=r.distribution([c-b for a,b,c in samples]),
  e2e_ns=r.distribution([c-a for a,b,c in samples]))

def run(a,mode,burst,rep):
 env=os.environ|dict(NAZO81_EXECUTION='inline' if mode=='inline' else 'isolated',NAZO82_QUIET='1' if mode=='quiet' else '0')
 fullparent=time.process_time_ns();fullchild=resource.getrusage(resource.RUSAGE_CHILDREN);fullstart=time.monotonic_ns()
 with tempfile.TemporaryDirectory() as tmp:
  trace=Path(tmp)/'counts'
  if a.preload:env.update(LD_PRELOAD=str(a.preload),NAZO81_COST_FILE=str(trace))
  with r.server('nazo',a.binary,a.core,512,sync=True,env=env) as (addr,proc):
   with r.connection(addr) as conn:
    assert r.command(conn,b'SET',b'victim',b'v'*64)==b'+OK\r\n'
   epoch=time.monotonic()+.25;seconds=a.reads/a.rate
   recv,send=mp.Pipe(False);child=mp.Process(target=writer,args=(addr,a.writer,epoch,seconds,a.writes,send)) if a.writes else None
   s0=p.cpu(proc.pid);u0=time.process_time_ns();start=time.monotonic_ns()
   before=c.switches(proc.pid)
   if a.preload:proc.send_signal(signal.SIGUSR1)
   if child:child.start()
   mon=p.Monitor(proc.pid,[os.getpid()]+([child.pid] if child else []))
   reads=reader(addr,epoch,a.reads,a.rate,burst)
   if child:
    child.join(20);assert child.exitcode==0;wr=recv.recv()
   else:wr=dict(commands=0,cpu_ns=0,tcp_ns=dict(count=0),generator_ns=dict(count=0))
   end=time.monotonic_ns();sc=p.cpu(proc.pid)-s0;cc=time.process_time_ns()-u0+wr['cpu_ns']
   after=c.switches(proc.pid);memory=mon.close()
   counts=c.finish(proc,trace) if a.preload else None
   n=reads['completed']+wr['commands']
   with r.connection(addr) as conn:
    assert r.command(conn,b'GET',b'victim')==b'v'*64
    assert r.command(conn,b'GET',b'busy')==(str(a.writes).encode() if a.writes else None)
   row=dict(mode=mode,burst=burst,rep=rep,reads=reads,writes=wr,commands=n,
    matched_complete=(reads['refused']==0),wall_ns=end-start,throughput=n*1e9/(end-start),
    server_cpu_ns_op=sc/n,total_cpu_ns_op=(sc+cc)/n,client_cpu_ns_op=cc/n,server_cores=sc/(end-start),
    resources=memory,switches={k:after[k]-before[k] for k in before},syscalls=counts,errors=0,correct=True)
 after=resource.getrusage(resource.RUSAGE_CHILDREN)
 childcpu=round((after.ru_utime+after.ru_stime-fullchild.ru_utime-fullchild.ru_stime)*1e9)
 row.update(full_total_cpu_ns_op=(childcpu+time.process_time_ns()-fullparent)/row['commands'],
  lifecycle_wall_ns=time.monotonic_ns()-fullstart,elf_sha256=hashlib.sha256(a.binary.read_bytes()).hexdigest(),
  script_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest())
 return row

def main():
 q=argparse.ArgumentParser()
 q.add_argument('--binary',type=Path,required=True);q.add_argument('--output',type=Path,required=True)
 for k in ['core','client','writer']:q.add_argument('--'+k,type=int,required=True)
 q.add_argument('--reads',type=int,default=120000);q.add_argument('--rate',type=int,default=5000)
 q.add_argument('--writes',type=int,default=0);q.add_argument('--rounds',type=int,default=3)
 q.add_argument('--bursts',default='1,64');q.add_argument('--modes',default='inline,lane,quiet')
 q.add_argument('--preload',type=Path);a=q.parse_args();os.sched_setaffinity(0,{a.client})
 assert all(a.reads%int(x)==0 for x in a.bursts.split(','))
 with open(r.LOCK,'a') as lock,a.output.open('x') as out:
  fcntl.flock(lock,fcntl.LOCK_EX)
  modes=a.modes.split(',')
  for burst in map(int,a.bursts.split(',')):
   for rep in range(a.rounds):
    order=modes[rep%len(modes):]+modes[:rep%len(modes)]
    for mode in order:
     row=run(a,mode,burst,rep)
     print(json.dumps(row),file=out,flush=True)
     print(burst,rep,mode,'cpu',round(row['server_cpu_ns_op']),'refused',row['reads']['refused'],flush=True)
if __name__=='__main__':main()

