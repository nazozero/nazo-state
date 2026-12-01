#!/usr/bin/env python3
"""Paired deployed-service checks. CPU includes every service/client thread."""
import argparse,fcntl,hashlib,json,multiprocessing as mp,os,socket,sys,tempfile,threading,time
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent.parent/'round77'))
import study as r

def cpu(pid):
    return sum(int(p.read_text().split()[0]) for p in Path(f'/proc/{pid}/task').glob('*/schedstat'))

def queues(pid):
    sockets=set()
    for fd in Path(f'/proc/{pid}/fd').iterdir():
        try:v=fd.readlink().name
        except OSError:continue
        if v.startswith('socket:['):sockets.add(v[8:-1])
    rows=[x.split()[4] for x in Path(f'/proc/{pid}/net/tcp').read_text().splitlines()[1:] if x.split()[9] in sockets]
    return dict(tx_bytes=sum(int(x.split(':')[0],16) for x in rows),rx_bytes=sum(int(x.split(':')[1],16) for x in rows))

class Monitor:
    def __init__(self,server,clients):
        self.server=server;self.clients=clients;self.peak={};self.stop=threading.Event();self.ticks=0;self.observer_cpu_ns=0
        self.sample();self.thread=threading.Thread(target=self.run);self.thread.start()
    def sample(self):
        try:
            s=r.resources(self.server);c=[r.resources(pid) for pid in self.clients]
            row={f'server_{k}_kib':v for k,v in s.items()}
            row.update({f'client_{k}_kib':sum(x[k] for x in c) for k in s})
            row.update({f'total_{k}_kib':s[k]+sum(x[k] for x in c) for k in s})
            if self.ticks%10==0:row.update(queues(self.server))
            self.ticks+=1
            for k,v in row.items():self.peak[k]=max(self.peak.get(k,0),v)
        except (FileNotFoundError,ProcessLookupError,KeyError):pass
    def run(self):
        c0=time.thread_time_ns()
        while not self.stop.wait(.1):self.sample()
        self.observer_cpu_ns=time.thread_time_ns()-c0
    def close(self):self.stop.set();self.thread.join();self.sample();return self.peak|dict(observer_cpu_ns=self.observer_cpu_ns)

def batch(a,arm,case,rep,counting=False):
    binary=getattr(a,arm);clients=4 if case=='set64' else 1
    n=1024 if counting else a.commands;assert n%(64*clients)==0
    with tempfile.TemporaryDirectory() as temp:
        gate=Path(temp)/'gate';log=Path(temp)/'sync'
        env=os.environ.copy()
        if counting:env.update(LD_PRELOAD=str(a.preload),NAZO77_SYNC_GATE=str(gate),NAZO77_SYNC_LOG=str(log))
        with r.server('nazo',binary,a.core,512,sync=True,env=env) as (addr,proc):
            barrier=threading.Barrier(clients+1);errors=[];samples=[];returned=[]
            def caller(i):
                try:
                    key=b'x' if case=='same' else f'writer:{i}'.encode()
                    payload=(r.frame(b'INCR',key) if case=='same' else r.frame(b'SET',key,b'v'*64))*64
                    with r.connection(addr) as c:
                        local=[];barrier.wait(timeout=10)
                        for b in range(n//clients//64):
                            start=time.monotonic_ns();c[0].sendall(payload)
                            for j in range(64):
                                value=r.read(c[1]);end=time.monotonic_ns()
                                assert value==(b*64+j+1 if case=='same' else b'+OK\r\n'),value
                                if not counting:local.append(end-start)
                        returned.append(n//clients);samples.extend(local)
                except BaseException as e:errors.append(repr(e));barrier.abort()
            ts=[threading.Thread(target=caller,args=(i,)) for i in range(clients)]
            for t in ts:t.start()
            monitor=Monitor(proc.pid,[os.getpid()]);c0=cpu(proc.pid);u0=time.process_time_ns()
            if counting:gate.touch()
            start=time.monotonic_ns();barrier.wait(timeout=10)
            for t in ts:t.join(900);assert not t.is_alive()
            end=time.monotonic_ns();sc=cpu(proc.pid)-c0;cc=time.process_time_ns()-u0
            if counting:gate.unlink()
            peak=monitor.close();assert not errors,errors;assert sum(returned)==n
            with r.connection(addr) as c:
                if case=='same':assert r.command(c,b'GET',b'x')==str(n).encode()
                else:
                    for i in range(4):assert r.command(c,b'GET',f'writer:{i}'.encode())==b'v'*64
            spans=[list(map(int,x.split(','))) for x in log.read_text().splitlines()] if counting else []
            if counting:assert len(spans)==n and all(x[-1]==0 for x in spans)
            return dict(panel='batch',arm=arm,case=case,rep=rep,commands=n,clients=clients,pipeline=64,
                counting=counting,wall_ns=end-start,throughput=n*1e9/(end-start),server_cpu_ns_op=sc/n,
                client_cpu_ns_op=cc/n,total_cpu_ns_op=(sc+cc)/n,server_cores=sc/(end-start),
                memory_and_kernel_peak=peak,response_ns=r.distribution(samples),syncs=len(spans) if counting else None,
                errors=0,correct=True,scope='batch-common send to per-response client decode; paired instrumented client')

def opened(a,arm,rep):
    binary=getattr(a,arm)
    with r.server('nazo',binary,a.core,512,sync=True) as (addr,proc):
        with r.connection(addr) as c:assert r.command(c,b'SET',b'victim',b'v'*64)==b'+OK\r\n'
        epoch=time.monotonic()+.2;recv,send=mp.Pipe(False)
        writer=mp.Process(target=r.aggressor,args=(addr,'write',a.writer,64,epoch,a.seconds,send))
        c0=cpu(proc.pid);u0=time.process_time_ns();start=time.monotonic_ns();writer.start()
        monitor=Monitor(proc.pid,[os.getpid(),writer.pid])
        row,samples=r.victim(addr,epoch,a.seconds,a.client,a.rate)
        writer.join(20);assert writer.exitcode==0
        wr=recv.recv();sc=cpu(proc.pid)-c0;cc=time.process_time_ns()-u0+wr['cpu_ns'];end=time.monotonic_ns()
        peak=monitor.close();n=row['completed']+wr['commands']
        with r.connection(addr) as c:
            assert r.command(c,b'GET',b'busy')==b'updated'
            assert r.command(c,b'GET',b'victim')==b'v'*64
        return dict(panel='open',arm=arm,rep=rep,seconds=a.seconds,rate=a.rate,**row,writer=wr,
            commands=n,wall_ns=end-start,throughput=n*1e9/(end-start),server_cpu_ns_op=sc/n,
            client_cpu_ns_op=cc/n,total_cpu_ns_op=(sc+cc)/n,server_cores=sc/(end-start),
            memory_and_kernel_peak=peak,errors=0,correct=True,
            scope='GET offered independently at fixed rate; FIFO cap128; CPU denominator includes completed GET and SET; startup lead and drain included')

def main():
    p=argparse.ArgumentParser()
    for x in ('baseline','candidate','output'):p.add_argument('--'+x,type=Path,required=True)
    p.add_argument('--preload',type=Path)
    for x in ('core','client','writer'):p.add_argument('--'+x,type=int,required=True)
    p.add_argument('--panel',choices=['batch','open','count'],required=True)
    p.add_argument('--cases',default='same,set64');p.add_argument('--commands',type=int,default=100352)
    p.add_argument('--seconds',type=int,default=20);p.add_argument('--rate',type=int,default=5000)
    p.add_argument('--rounds',type=int,default=3)
    a=p.parse_args();os.sched_setaffinity(0,{a.client})
    with open(r.LOCK,'a') as lock,a.output.open('x') as out:
        fcntl.flock(lock,fcntl.LOCK_EX)
        for case in a.cases.split(',') if a.panel!='open' else ['open']:
            for rep in range(a.rounds):
                for arm in (('baseline','candidate') if rep%2==0 else ('candidate','baseline')):
                    row=opened(a,arm,rep) if case=='open' else batch(a,arm,case,rep,a.panel=='count')
                    row['binary_sha256']=hashlib.sha256(getattr(a,arm).read_bytes()).hexdigest()
                    row['script_sha256']=hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
                    print(json.dumps(row),file=out,flush=True)
                    print(case,rep,arm,round(row['throughput']),round(row['total_cpu_ns_op']),flush=True)
if __name__=='__main__':main()
