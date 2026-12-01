#!/usr/bin/env python3
"""Software counters explain added work; these are not performance ranking runs."""
import argparse,contextlib,fcntl,json,os,signal,struct,tempfile,time
from pathlib import Path
import perf81 as p
r=p.r
names=['read','write','recv','send','epoll_wait','epoll_add','epoll_mod','epoll_del']
def switches(pid):
    out={}
    for task in Path(f'/proc/{pid}/task').iterdir():
        s=dict(line.split(':',1) for line in (task/'status').read_text().splitlines() if ':' in line)
        for name in ['voluntary_ctxt_switches','nonvoluntary_ctxt_switches']:
            out[name]=out.get(name,0)+int(s[name])
    return out

def finish(proc,path):
    proc.send_signal(signal.SIGUSR2);until=time.monotonic()+3
    while not path.exists():assert time.monotonic()<until;time.sleep(.001)
    return dict(zip(names,struct.unpack('=8Q',path.read_bytes())))

def main():
    q=argparse.ArgumentParser()
    for k in ['baseline','candidate','study','preload','output']:q.add_argument('--'+k,type=Path,required=True)
    for k in ['core','client','writer']:q.add_argument('--'+k,type=int,required=True)
    a=q.parse_args();a.seconds=5;a.rate=5000;os.sched_setaffinity(0,{a.client})
    with open(r.LOCK,'a') as lock,a.output.open('x') as out:
        fcntl.flock(lock,fcntl.LOCK_EX)
        original=r.server
        stats={}
        @contextlib.contextmanager
        def server(*args,**kwargs):
            with tempfile.TemporaryDirectory() as tmp:
                path=Path(tmp)/'cost';env=kwargs.pop('env',None) or os.environ.copy()
                env.update(LD_PRELOAD=str(a.preload),NAZO81_COST_FILE=str(path))
                with original(*args,**kwargs,env=env) as result:
                    proc=result[1];before=switches(proc.pid);proc.send_signal(signal.SIGUSR1)
                    yield result
                    stats.clear();stats.update(finish(proc,path));after=switches(proc.pid)
                    stats.update({k:after[k]-before[k] for k in before})
        r.server=server
        for rep in range(3):
            for arm in (('baseline','candidate') if rep%2==0 else ('candidate','baseline')):
                row=p.opened(a,arm,rep)
                print(json.dumps(dict(panel='open_software_cost',arm=arm,rep=rep,offered=row['offered'],completed=row['completed'],dropped=row['dropped'],writer=row['writer']['commands'],counts=stats)),file=out,flush=True)
        r.server=original
        for shot in (1,0):
            with tempfile.TemporaryDirectory() as tmp:
                path=Path(tmp)/'cost';env=os.environ|dict(LD_PRELOAD=str(a.preload),NAZO81_COST_FILE=str(path),NAZO81_ONESHOT=str(shot))
                with original('nazo',a.study,a.core,sync=True,env=env) as (addr,proc),r.connection(addr) as c:
                    assert r.command(c,b'SET',b'v',b'v')==b'+OK\r\n'
                    proc.send_signal(signal.SIGUSR1);time.sleep(.01)
                    for _ in range(4096):assert r.command(c,b'GET',b'v')==b'v'
                    result=finish(proc,path)
                    assert result['epoll_mod']>4000 if shot else result['epoll_mod']==0,result
                print(json.dumps(dict(panel='same_elf_notification',oneshot=bool(shot),commands=4096,counts=result,correct=True)),file=out,flush=True)
    print('software cost controls complete')
if __name__=='__main__':main()
