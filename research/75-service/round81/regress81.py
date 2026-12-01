#!/usr/bin/env python3
"""Correctness across the new lane/read boundary, including native directories."""
import argparse,fcntl,hashlib,json,os,runpy,socket,struct,subprocess,sys,tempfile,time
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent.parent/'round79'))
import regress79 as q
sys.path.insert(0,str(Path(__file__).resolve().parent.parent/'round77'))
import check as c77

def crash(a,disconnect):
    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp);gate=root/'gate';entered=root/'entered';release=root/'release';log=root/'sync'
        env=os.environ|dict(LD_PRELOAD=str(a.gate),NAZO78_GATE=str(gate),NAZO78_ENTERED=str(entered),NAZO78_RELEASE=str(release),NAZO78_LOG=str(log))
        with q.server('nazo',a.candidate,a.core,limit=2,directory=root/'db',sync=True,env=env) as (addr,proc):
            with q.peer(addr) as ctl:
                assert q.command(ctl,b'SET',b'confirmed',b'yes')==b'+OK\r\n'
            s=socket.create_connection(addr,3);s.sendall(q.frame(b'PING'));assert s.recv(64)==b'+PONG\r\n'
            gate.touch();s.sendall(q.frame(b'SET',b'uncertain',b'v')+q.frame(b'SET',b'suffix',b'bad'))
            until=time.monotonic()+5
            while not entered.exists():assert time.monotonic()<until;time.sleep(.001)
            if disconnect:
                s.setsockopt(socket.SOL_SOCKET,socket.SO_LINGER,struct.pack('ii',1,0));s.close()
                with q.peer(addr) as ctl:assert q.command(ctl,b'PING')==b'+PONG\r\n'
                release.touch();time.sleep(.1)
                with q.peer(addr) as ctl:assert q.command(ctl,b'GET',b'confirmed')==b'yes'
            else:
                proc.kill();proc.wait();s.close()
        with q.server('nazo',a.candidate,a.core,directory=root/'db',sync=True) as (addr,proc),q.peer(addr) as ctl:
            assert q.command(ctl,b'GET',b'confirmed')==b'yes'
            assert q.command(ctl,b'GET',b'uncertain')==b'v'
            assert q.command(ctl,b'GET',b'suffix') is None
        return dict(panel='inflight_disconnect' if disconnect else 'inflight_sigkill',confirmed=True,uncertain_complete_frame_survives=True,suffix_absent=True,correct=True)

def main():
    p=argparse.ArgumentParser()
    for x in ('candidate','fixture','error','gate','output'):p.add_argument('--'+x,type=Path,required=True)
    p.add_argument('--core',type=int,required=True);p.add_argument('--client',type=int,required=True)
    a=p.parse_args();os.sched_setaffinity(0,{a.client})
    with open(c77.LOCK,'a') as lock,a.output.open('x') as out:
        fcntl.flock(lock,fcntl.LOCK_EX)
        def emit(x):print(json.dumps(x),file=out,flush=True)
        emit(dict(panel='ack_sigkill',**c77.durable(a.candidate,a.core),correct=True))
        emit(dict(panel='reported_sync_error',**c77.failure(a.candidate,a.core,a.error),correct=True))
        for disconnect in (False,True):emit(crash(a,disconnect))
        with q.server('nazo',a.candidate,a.core,sync=True) as (addr,proc):
            emit(dict(panel='ttl_exists',**q.exact(addr),correct=True))
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)/'db';target=int(time.time()*1000)+3600000
            subprocess.run([a.fixture,'seed',root,str(target)],check=True,capture_output=True)
            before=q.fingerprint(root)
            with q.server('nazo',a.candidate,a.core,directory=root,sync=True) as (addr,proc),q.peer(addr) as c:
                commands=[(b'GETDEL',b'large'),(b'GETSET',b'large',b'new'),(b'SET',b'large',b'new',b'GET'),
                    (b'SET',b'large',b'new',b'GET',b'PXAT',b'1'),(b'GETEX',b'large',b'PERSIST'),
                    (b'GETEX',b'large',b'PX',b'60000'),(b'GETEX',b'large',b'PXAT',b'1')]
                for row in commands:
                    assert q.command(c,*row)==b'-ERR value exceeds service limit\r\n'
                    assert q.command(c,b'STRLEN',b'large')==524289
                    assert q.command(c,b'PEXPIREAT',b'large',str(target).encode(),b'GT')==0
                    assert q.command(c,b'PEXPIREAT',b'large',str(target).encode(),b'LT')==0
            assert before==q.fingerprint(root)
            subprocess.run([a.fixture,'verify',root,str(target)],check=True,capture_output=True)
            emit(dict(panel='native_oversize',rejected=len(commands),unchanged_value_deadline_and_wal=True,correct=True))
    print('boundary regressions passed')
if __name__=='__main__':main()
