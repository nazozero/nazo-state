#!/usr/bin/env python3
"""Bounded Sync execution only; no repeat of historical service panels."""
import argparse, contextlib, fcntl, hashlib, json, os, socket, sys, tempfile, threading, time
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent.parent/'round77'))
# Keep the historical helper under its original module identity.
import importlib.util
spec=importlib.util.spec_from_file_location('r77',Path(__file__).resolve().parent.parent/'round77/study.py')
r=importlib.util.module_from_spec(spec);spec.loader.exec_module(r)

def cpu(pid):
    return sum(int(p.read_text().split()[0]) for p in Path(f'/proc/{pid}/task').glob('*/schedstat'))

def env_for(arm, args, gate=None, log=None):
    env=os.environ.copy()
    env['NAZO78_EXECUTION']='inline' if arm=='inline' else 'pool'
    env['NAZO78_WORKERS']='1' if arm=='one' else '4'
    if gate is not None:
        env.update(LD_PRELOAD=str(args.preload),NAZO77_SYNC_GATE=str(gate),NAZO77_SYNC_LOG=str(log),NAZO77_SYNC_DELAY_US=str(args.delay))
    return env

def binary(args,arm):return getattr(args,arm) if arm in ('redis','valkey') else args.candidate
def vendor(arm):return arm if arm in ('redis','valkey') else 'nazo'

def batch(args,arm,rep,clients,pipeline,shared,size,phase):
    with tempfile.TemporaryDirectory(prefix='nazo78-batch-') as tmp:
        gate,log=Path(tmp)/'gate',Path(tmp)/'sync.csv'
        env=env_for(arm,args,gate if phase=='count' else None,log)
        with r.server(vendor(arm),binary(args,arm),args.core,512,sync=True,env=env) as (addr,proc):
            count=args.commands//clients
            assert count%pipeline==0
            barrier=threading.Barrier(clients+1); failures=[]; returned=[]
            def caller(i):
                try:
                    key=b'shared' if shared else f'writer:{i}'.encode()
                    with r.connection(addr) as c:
                        payload=(r.frame(b'SET',key,b'x'*size) if size else r.frame(b'INCR',key))*pipeline
                        values=[]
                        barrier.wait(timeout=10)
                        for _ in range(count//pipeline):
                            c[0].sendall(payload)
                            for _ in range(pipeline):
                                value=r.read(c[1])
                                if size:assert value==b'+OK\r\n'
                                else:values.append(value)
                        if not size:
                            assert all(a<b for a,b in zip(values,values[1:]))
                            returned.extend(values)
                except BaseException as e:failures.append(repr(e));barrier.abort()
            threads=[threading.Thread(target=caller,args=(i,)) for i in range(clients)]
            for t in threads:t.start()
            # Threads only connect before the barrier; the log includes work only.
            baseline=r.resources(proc.pid); c0=cpu(proc.pid); client0=time.process_time_ns()
            if phase=='count':gate.touch()
            start=time.monotonic_ns();barrier.wait(timeout=10)
            peak=baseline.copy()
            while any(t.is_alive() for t in threads):
                snap=r.resources(proc.pid)
                peak={k:max(v,snap[k]) for k,v in peak.items()}
                for t in threads:t.join(.002)
                assert time.monotonic_ns()-start<120e9,'bounded work timeout'
            end=time.monotonic_ns();server_cpu=cpu(proc.pid)-c0;client_cpu=time.process_time_ns()-client0
            if phase=='count':gate.unlink()
            assert not failures,failures
            if not size:
                expected=list(range(1,args.commands+1)) if shared else sorted(list(range(1,count+1))*clients)
                assert sorted(returned)==expected
            with r.connection(addr) as c:
                for i in range(1 if shared else clients):
                    key=b'shared' if shared else f'writer:{i}'.encode()
                    assert r.command(c,b'GET',key)==(b'x'*size if size else str(args.commands if shared else count).encode())
            spans=[list(map(int,l.split(','))) for l in log.read_text().splitlines()] if log.exists() else []
            assert all(x[-1]==0 for x in spans)
            return dict(panel='batch',arm=arm,rep=rep,clients=clients,pipeline=pipeline,shared=shared,value_bytes=size,
                phase=phase,commands=args.commands,wall_ns=end-start,throughput=args.commands*1e9/(end-start),
                server_cpu_ns=server_cpu,client_cpu_ns=client_cpu,total_cpu_ns_op=(server_cpu+client_cpu)/args.commands,
                server_cpu_ns_op=server_cpu/args.commands,server_cores=server_cpu/(end-start),server_peak_kib=peak,
                server_final_kib=r.resources(proc.pid),sync_calls=len(spans) if spans else None,
                real_sync_ns=r.distribution([x[2]-x[1] for x in spans]),correct=True)

def opened(args,arm,rep):
    import multiprocessing as mp
    with tempfile.TemporaryDirectory(prefix='nazo78-open-') as tmp:
        env=env_for(arm,args)
        with r.server(vendor(arm),binary(args,arm),args.core,512,sync=True,env=env) as (addr,proc):
            with r.connection(addr) as c:assert r.command(c,b'SET',b'victim',b'v'*64)==b'+OK\r\n'
            epoch=time.monotonic()+.2
            recv,send=mp.Pipe(False)
            writer=mp.Process(target=r.aggressor,args=(addr,'write',args.writer,64,epoch,args.seconds,send))
            c0=cpu(proc.pid);writer.start()
            row,samples=r.victim(addr,epoch,args.seconds,args.client,args.rate)
            writer.join(20);assert writer.exitcode==0
            aggressor=recv.recv()
            server_cpu=cpu(proc.pid)-c0
            return dict(panel='open',arm=arm,rep=rep,seconds=args.seconds,rate=args.rate,**row,aggressor=aggressor,
                server_cpu_ns=server_cpu,server_kib=r.resources(proc.pid),
                total_cpu_ns_op=(server_cpu+row['probe_cpu_ns']+aggressor['cpu_ns'])/(row['completed']+aggressor['commands']),correct=True)

def main():
    p=argparse.ArgumentParser()
    for name in ('candidate','preload','redis','valkey'):p.add_argument('--'+name,type=Path)
    p.add_argument('--output',type=Path,required=True)
    p.add_argument('--core',type=int,required=True);p.add_argument('--client',type=int,required=True)
    p.add_argument('--writer',type=int,required=True)
    p.add_argument('--panel',choices=['batch','open'],required=True)
    p.add_argument('--arms',default='inline,one,pool');p.add_argument('--rounds',type=int,default=3)
    p.add_argument('--commands',type=int,default=1024);p.add_argument('--seconds',type=int,default=20)
    p.add_argument('--rate',type=int,default=5000);p.add_argument('--delay',type=int,default=0)
    p.add_argument('--phase',choices=['count','performance'],default='performance')
    p.add_argument('--cases',default='1:64:0:0,4:64:0:0,4:64:1:0,16:64:0:0,4:64:0:64,4:64:0:4096')
    args=p.parse_args();os.sched_setaffinity(0,{args.client})
    arms=args.arms.split(',')
    with open(r.LOCK,'a') as lock,args.output.open('x') as output:
        fcntl.flock(lock,fcntl.LOCK_EX)
        for rep in range(args.rounds):
            order=arms[rep%len(arms):]+arms[:rep%len(arms)]
            for case in args.cases.split(',') if args.panel=='batch' else ['open']:
                for arm in order:
                    row=batch(args,arm,rep,*map(int,case.split(':')),args.phase) if args.panel=='batch' else opened(args,arm,rep)
                    row['binary_sha256']=hashlib.sha256(binary(args,arm).read_bytes()).hexdigest()
                    print(json.dumps(row),file=output,flush=True)
                    print(json.dumps({k:row[k] for k in ('panel','arm','rep','correct')}),flush=True)
if __name__=='__main__':main()
