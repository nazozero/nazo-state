#!/usr/bin/env python3
"""Small fixed-work paired check of corrected service; no grouped arm is ranked."""
import argparse, fcntl, hashlib, json, os, sys, tempfile, threading, time
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent.parent/'round77'))
import study as r
def cpu(pid):return sum(int(p.read_text().split()[0]) for p in Path(f'/proc/{pid}/task').glob('*/schedstat'))
def run(a,arm,case,rep,counting):
    binary=a.baseline if arm=='baseline' else a.fixed
    with tempfile.TemporaryDirectory() as tmp:
        gate=Path(tmp)/'gate';log=Path(tmp)/'sync.csv';env=os.environ.copy()
        if counting:env.update(LD_PRELOAD=str(a.preload),NAZO80_GATE=str(gate),NAZO80_LOG=str(log))
        with r.server('nazo',binary,a.core,128,sync=True,env=env) as (addr,p),r.connection(addr) as c:
            keys=[f'key:{i}'.encode() for i in range(64)]
            payload=r.frame(b'INCR',b'x')*64 if case=='same' else b''.join(r.frame(b'SET',k,b'x'*64) for k in keys)
            n=1024 if counting else a.commands;assert n%64==0
            peak=r.resources(p.pid);client_peak=r.resources(os.getpid())
            stop=threading.Event()
            def monitor():
                while not stop.wait(.02):
                    s=r.resources(p.pid);q=r.resources(os.getpid())
                    for k in peak:peak[k]=max(peak[k],s[k]);client_peak[k]=max(client_peak[k],q[k])
            monitor_thread=threading.Thread(target=monitor);monitor_thread.start()
            if counting:gate.touch()
            c0=cpu(p.pid);client0=time.process_time_ns();start=time.monotonic_ns();lat=[];total=0
            for b in range(n//64):
                t=time.monotonic_ns();c[0].sendall(payload)
                for j in range(64):
                    value=r.read(c[1]);done=time.monotonic_ns()
                    assert value==(b*64+j+1 if case=='same' else b'+OK\r\n')
                    lat.append(done-t);total+=1
            end=time.monotonic_ns();scpu=cpu(p.pid)-c0;ccpu=time.process_time_ns()-client0
            if counting:gate.unlink()
            stop.set();monitor_thread.join()
            if case=='same':assert r.command(c,b'GET',b'x')==str(n).encode()
            else:
                for key in keys:assert r.command(c,b'GET',key)==b'x'*64
            spans=[list(map(int,l.split(','))) for l in log.read_text().splitlines()] if counting else []
            if counting:assert len(spans)==n and all(x[3:]==[0,0] for x in spans)
            return dict(panel='fixed_service',arm=arm,case=case,rep=rep,commands=n,counting=counting,
                binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),throughput=n*1e9/(end-start),
                server_cpu_ns_op=scpu/n,client_cpu_ns_op=ccpu/n,total_cpu_ns_op=(scpu+ccpu)/n,
                server_cores=scpu/(end-start),server_peak_kib=peak,client_peak_kib=client_peak,
                tcp_response_ns=r.distribution(lat),syncs=len(spans) if counting else None,
                error_count=0,correct=True,measurement='client per-response clocks; pipeline common send origin; client CPU includes sampler')
def main():
    p=argparse.ArgumentParser()
    for k in ('baseline','fixed','preload','output'):p.add_argument('--'+k,type=Path,required=True)
    p.add_argument('--core',type=int,required=True);p.add_argument('--client',type=int,required=True)
    p.add_argument('--cases',default='same,independent');p.add_argument('--commands',type=int,default=100352);p.add_argument('--rounds',type=int,default=3)
    a=p.parse_args();os.sched_setaffinity(0,{a.client})
    with open(r.LOCK,'a') as lock,a.output.open('x') as out:
        fcntl.flock(lock,fcntl.LOCK_EX)
        for case in a.cases.split(','):
            for arm in ('baseline','fixed'):
                row=run(a,arm,case,-1,True);print(json.dumps(row),file=out,flush=True)
            for rep in range(a.rounds):
                for arm in (('baseline','fixed') if rep%2==0 else ('fixed','baseline')):
                    row=run(a,arm,case,rep,False);print(json.dumps(row),file=out,flush=True)
                    print(case,rep,arm,round(row['throughput']),flush=True)
if __name__=='__main__':main()

