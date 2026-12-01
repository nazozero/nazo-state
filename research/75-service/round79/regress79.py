#!/usr/bin/env python3
"""Real RESP requests, exact expiry after reopen, native oversize and syscall failures."""
import argparse, contextlib, errno, hashlib, json, os, socket, subprocess, sys, tempfile, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from server_harness import server, frame
@contextlib.contextmanager
def peer(addr):
    with socket.create_connection(addr,2) as s,s.makefile('rb') as f:
        s.settimeout(3);yield s,f
def read(f):
    line=f.readline()
    if not line:raise EOFError()
    if line[:1]==b':':return int(line[1:])
    if line[:1]==b'$':
        n=int(line[1:])
        if n<0:return None
        v=f.read(n);assert f.read(2)==b'\r\n';return v
    return line
def command(c,*args):
    c[0].sendall(frame(*args));return read(c[1])
def batch(c,rows):
    c[0].sendall(b''.join(frame(*row) for row in rows));return [read(c[1]) for row in rows]
def fingerprint(root):
    return {str(p.relative_to(root)):hashlib.sha256(p.read_bytes()).hexdigest() for p in root.rglob('*') if p.is_file()}
def exact(addr):
    n=0
    with peer(addr) as c:
        for cmd,unit in ((b'PEXPIREAT',1),(b'EXPIREAT',1000)):
            target=int(time.time()*1000)+3600000
            target=target//unit
            for flag in (b'GT',b'LT'):
                for delta in (-1,0,1):
                    for _ in range(24):
                        x=str(target).encode(); y=str(target+delta).encode()
                        got=batch(c,[(b'SET',b'clock',b'v'),(cmd,b'clock',x),(cmd,b'clock',y,flag)])
                        assert got==[b'+OK\r\n',1,int(delta>0 if flag==b'GT' else delta<0)],(cmd,flag,delta,got)
                        n+=1
        # An expired common deadline must not create partial visibility among distinct keys.
        keys=[f'e:{i}'.encode() for i in range(63)]
        observed=[]
        for wave in range(40):
            at=str(int(time.time()*1000)+20).encode()
            got=batch(c,[(b'SET',k,b'v',b'PXAT',at) for k in keys]);assert got==[b'+OK\r\n']*63
            for _ in range(30):
                v=command(c,b'EXISTS',*keys);assert v in (0,63),v;observed.append(v)
            v=command(c,b'EXISTS',*([keys[0]]*63));assert v in (0,63)
        return dict(adjacent_and_equal=n,exists_distinct=len(observed),exists_duplicates=40,returns=sorted(set(observed)))
def main():
    p=argparse.ArgumentParser()
    for x in ('binary','fixture','preload','output'):p.add_argument('--'+x,type=Path,required=True)
    p.add_argument('--core',type=int,required=True);p.add_argument('--client',type=int,required=True)
    a=p.parse_args();os.sched_setaffinity(0,{a.client})
    rows=[]
    for sync in (False,True):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)/'db'
            with server('nazo',a.binary,a.core,directory=root,sync=sync) as (addr,proc):
                result=exact(addr)
                with peer(addr) as c:
                    target=int(time.time()*1000)+3600000
                    assert command(c,b'SET',b'reopen',b'v',b'PXAT',str(target).encode())==b'+OK\r\n'
            if sync:
                with server('nazo',a.binary,a.core,directory=root,sync=True) as (addr,proc),peer(addr) as c:
                    for flag,d in ((b'GT',0),(b'LT',0),(b'GT',1),(b'LT',-1)):
                        assert command(c,b'PEXPIREAT',b'reopen',str(target+d).encode(),flag)==int(d!=0)
                result['exact_reopen_comparisons']=4
            rows.append(dict(panel='ttl_exists',sync=sync,**result,correct=True))
    with tempfile.TemporaryDirectory() as tmp:
        root=Path(tmp)/'db';target=int(time.time()*1000)+3600000
        subprocess.run([a.fixture,'seed',root,str(target)],check=True,capture_output=True)
        before=fingerprint(root)
        with server('nazo',a.binary,a.core,directory=root,sync=True) as (addr,proc),peer(addr) as c:
            commands=[(b'GETDEL',b'large'),(b'GETSET',b'large',b'new'),(b'SET',b'large',b'new',b'GET'),
                (b'SET',b'large',b'new',b'GET',b'PXAT',b'1'),(b'GETEX',b'large',b'PERSIST'),
                (b'GETEX',b'large',b'PX',b'60000'),(b'GETEX',b'large',b'PXAT',b'1')]
            for row in commands:
                assert command(c,*row)==b'-ERR value exceeds service limit\r\n'
                assert command(c,b'STRLEN',b'large')==524289
                assert command(c,b'PEXPIREAT',b'large',str(target).encode(),b'GT')==0
                assert command(c,b'PEXPIREAT',b'large',str(target).encode(),b'LT')==0
        assert before==fingerprint(root)
        subprocess.run([a.fixture,'verify',root,str(target)],check=True,capture_output=True)
        rows.append(dict(panel='native_oversize',rejected_commands=len(commands),unchanged_value_deadline=True,journal_unchanged=True,correct=True))
    tests=[('accept',x) for x in (errno.ECONNABORTED,errno.ENETDOWN,errno.EPROTO,errno.ENOPROTOOPT,
        errno.EHOSTDOWN,errno.ENONET,errno.EHOSTUNREACH,errno.EOPNOTSUPP,errno.ENETUNREACH,
        errno.EMFILE,errno.ENFILE,errno.ENOBUFS,errno.ENOMEM)]
    tests += [('epoll',errno.ENOSPC),('epoll',errno.ENOMEM)]
    for kind,error in tests:
        with tempfile.TemporaryDirectory() as tmp:
            arm=Path(tmp)/'arm';env=os.environ|dict(LD_PRELOAD=str(a.preload),NAZO79_ARM=str(arm))
            with server('nazo',a.binary,a.core,limit=2,env=env) as (addr,proc),peer(addr) as old:
                assert command(old,b'PING')==b'+PONG\r\n'
                arm.write_text(f'{kind} {error}')
                new=socket.create_connection(addr,2)
                until=time.monotonic()+3
                while arm.exists():
                    assert time.monotonic()<until;time.sleep(.001)
                assert command(old,b'PING')==b'+PONG\r\n'
                new.close();time.sleep(.08)
                with peer(addr) as replacement:assert command(replacement,b'PING')==b'+PONG\r\n'
                assert command(old,b'PING')==b'+PONG\r\n';assert proc.poll() is None
            rows.append(dict(panel='admission',syscall=kind,errno=error,existing_live=True,slot_reused=True,correct=True))
    a.output.write_text(''.join(json.dumps(x)+'\n' for x in rows))
    print(json.dumps(dict(rows=len(rows),all_correct=all(x['correct'] for x in rows),binary_sha256=hashlib.sha256(a.binary.read_bytes()).hexdigest())))
if __name__=='__main__':main()

