"""MONITOR stream, command admission, nested execution, redaction and RESET oracle."""
import argparse
from contextlib import closing
import hashlib
import json
from pathlib import Path
import re
import queue
import threading
from tempfile import TemporaryDirectory

from matrix import reference
from streams import server
from wire import Connection


def send(c, *args):
    raw=[v if isinstance(v,bytes) else str(v).encode() for v in args]
    c.sock.sendall(b'*%d\r\n'%len(raw)+b''.join(b'$%d\r\n'%len(v)+v+b'\r\n' for v in raw))


def normalize(frame):
    if frame[0]!='+':return frame
    match=re.fullmatch(r'\d+\.\d{6} \[(\d+) (lua|[^\]]+)\] (.*)',frame[1])
    if not match:return frame
    return ['monitor',int(match[1]),'lua' if match[2]=='lua' else 'client',match[3]]


def exercise(port, version):
    result=[]
    with closing(Connection(port,version)) as c,closing(Connection(port,version)) as m,closing(Connection(port,version)) as b:
        identifier=m.request('CLIENT','ID')[1]
        result.append(('arity',m.request('MONITOR','extra')))
        result.append(('start',m.request('MONITOR')))
        listing=c.request('CLIENT','LIST','ID',identifier)
        text=bytes.fromhex(listing[1]).decode()
        result.append(('client flag','flags=O' in text))
        counter=0
        def barrier(label):
            nonlocal counter
            counter+=1;marker=f'monitor-end-{counter}'
            b.request('ECHO',marker)
            frames=[]
            for _ in range(100):
                frame=normalize(m.read());frames.append(frame)
                if frame[0]=='monitor' and frame[-1]==f'"ECHO" "{marker}"':break
            else:raise AssertionError('monitor barrier missing')
            result.append((label,frames))
        c.request('SET',b'line\x00"\\\n',b'value\t\r\n\x01\xff')
        c.request('GET',b'line\x00"\\\n');c.request('GET','absent')
        c.request('HSET',b'line\x00"\\\n','f','v')
        c.request('SET');c.request('GET','one','two');c.request('DOES-NOT-EXIST')
        c.request('CONFIG','GET','maxmemory');c.request('AUTH','top-secret')
        c.request('CLIENT','SETNAME','observed-source');barrier('simple and rejected')
        c.request('SELECT',2);c.request('SET','selected','v');c.request('SELECT',0);barrier('databases')
        c.request('MULTI');c.request('SET','queued','v');c.request('GET','queued');barrier('queued')
        c.request('EXEC');barrier('exec')
        script="redis.call('SET','lua-key','v');return redis.call('GET','lua-key')"
        c.request('EVAL',script,0);c.request('EVAL',"return redis.call('MONITOR')",0);barrier('lua')
        c.request('MULTI');c.request('MONITOR');result.append(('exec monitor',c.request('EXEC')));barrier('monitor denied inside exec')
        # Repeated MONITOR deliberately produces no reply; a following PING is the barrier.
        send(m,'MONITOR');send(m,'PING')
        result.append(('monitor ping',m.read()))
        result.append(('monitor own command',normalize(m.read())))
        barrier('monitor commands')
        send(m,'RESET')
        result.append(('reset',m.read()))
        result.append(('normal after reset',m.request('PING')))
        listing=c.request('CLIENT','LIST','ID',identifier)
        result.append(('reset flag','flags=N' in bytes.fromhex(listing[1]).decode()))
    return result


def causal_order(port, version):
    count=300
    with closing(Connection(port,version)) as monitor,closing(Connection(port,version)) as setup:
        setup.request('SET','ordered-monitor',0);monitor.request('MONITOR')
        completed=queue.Queue()
        def worker(read):
            try:
                with closing(Connection(port,version)) as c:
                    rows=[]
                    for i in range(1,count+1):
                        result=c.request('GET','ordered-monitor') if read else c.request('SET','ordered-monitor',i)
                        if read:rows.append(int(bytes.fromhex(result[1])))
                completed.put((read,rows))
            except BaseException as error:completed.put(error)
        workers=[threading.Thread(target=worker,args=(read,),daemon=True) for read in (False,True)]
        for worker_thread in workers:worker_thread.start()
        actual=[]
        for _ in workers:
            outcome=completed.get(timeout=8)
            if isinstance(outcome,BaseException):raise outcome
            if outcome[0]:actual=outcome[1]
        for worker_thread in workers:worker_thread.join(timeout=1)
        setup.request('ECHO','causal-end')
        last=0;replayed=[]
        while True:
            event=normalize(monitor.read())
            if event[0]!='monitor':continue
            args=event[-1]
            if args=='"ECHO" "causal-end"':break
            if args=='"GET" "ordered-monitor"':replayed.append(last)
            match=re.fullmatch(r'"SET" "ordered-monitor" "(\d+)"',args)
            if match:last=int(match[1])
        assert len(replayed)==len(actual)==count,(len(replayed),len(actual))
        differences=sum(a!=b for a,b in zip(actual,replayed))
        assert not differences,(differences,'MONITOR causal inversions')
        return ('causal reads',count,differences)


def unblock_and_interrupt(port,version):
    with closing(Connection(port,version)) as monitor,closing(Connection(port,version)) as control:
        control.request('CONFIG','SET','busy-reply-threshold',1)
        monitor.request('MONITOR');completed=queue.Queue()
        def run(args):
            try:
                with closing(Connection(port,version)) as c:completed.put(c.request(*args))
            except BaseException as error:completed.put(error)
        def start(args):
            worker=threading.Thread(target=run,args=(args,),daemon=True);worker.start()
            while True:
                event=normalize(monitor.read())
                if event[0]=='monitor' and event[-1].startswith('"'+args[0]+'"'):return worker
        worker=start(('BLPOP','monitor-blocked',2))
        assert control.request('RPUSH','monitor-blocked','value')==[':','1']
        answer=completed.get(timeout=4);worker.join(timeout=1)
        assert answer==['*',[['$',b'monitor-blocked'.hex()],['$',b'value'.hex()]]],answer
        worker=start(('EVAL','while true do end',0))
        assert control.request('SCRIPT','KILL')==['+','OK']
        answer=completed.get(timeout=4);worker.join(timeout=1)
        assert isinstance(answer,list) and answer[0]=='-' and 'Script killed by user' in answer[1],answer
        return ('blocked command wakes',True),('script cancellation stays reachable',True)


def all_checks(port,version):
    return exercise(port,version)+[causal_order(port,version)]+list(unblock_and_interrupt(port,version))

def main():
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--redis-server',required=True);p.add_argument('--nazo-server');p.add_argument('--output',type=Path,required=True);a=p.parse_args()
    rows=[];differences=checks=0
    for version in (2,3):
        with reference(a,'bare') as port:expected=all_checks(port,version)
        if a.nazo_server:
            for mode in (None,'write-group','sync-group'):
                with TemporaryDirectory() as temporary:
                    with server(a.nazo_server,Path(temporary),mode) as port:actual=all_checks(port,version)
                for i,(x,y) in enumerate(zip(expected,actual)):
                    checks+=1
                    if x!=y:differences+=1;print(json.dumps(dict(version=version,mode=mode,index=i,reference=x,candidate=y)),flush=True)
                rows.append(dict(version=version,mode=mode or 'memory',reference=expected,candidate=actual))
        else:rows.append(dict(version=version,reference=expected))
    a.output.write_text(json.dumps(dict(checks=checks,differences=differences,rows=rows),indent=2)+'\n');print(json.dumps(dict(checks=checks,differences=differences)));raise SystemExit(bool(differences))
if __name__=='__main__':main()
