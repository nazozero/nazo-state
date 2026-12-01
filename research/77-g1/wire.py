"""Independent G1 black-box controls. Start a fresh server for each recovery case."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import select
import socket
import struct
import subprocess
import tempfile
import threading
import time
import zlib

def frame(*words):
    words = [w if isinstance(w, bytes) else str(w).encode() for w in words]
    return b'*%d\r\n' % len(words) + b''.join(b'$%d\r\n' % len(w) + w + b'\r\n' for w in words)

def decode(f):
    line = f.readline()
    if not line:
        return 'EOF'
    assert line.endswith(b'\r\n'), line
    tag, data = line[:1], line[1:-2]
    if tag in (b'-', b'+'):
        return line[:-2].decode()
    n = int(data)
    if tag == b':': return n
    if tag == b'*': return [decode(f) for _ in range(n)]
    assert tag == b'$'
    if n == -1: return None
    value = f.read(n)
    assert len(value) == n and f.read(2) == b'\r\n'
    return value

class Peer:
    def __init__(self, port):
        self.sock = socket.create_connection(('127.0.0.1',port),10)
        self.f = self.sock.makefile('rb')
    def call(self,*args):
        self.sock.sendall(frame(*args))
        return decode(self.f)
    def __enter__(self): return self
    def __exit__(self,*_):
        self.f.close()
        self.sock.close()

class Server:
    def __init__(self, binary, data, env=None):
        argv = [binary,'127.0.0.1:0','32'] + ([data] if data else [])
        self.p = subprocess.Popen(argv,env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
        try:
            ready,_,_ = select.select([self.p.stdout],[],[],20)
            assert ready, 'listen timeout'
            line = self.p.stdout.readline().decode().strip()
            self.port = int(line.rsplit(':',1)[1])
            assert hashlib.sha256(Path(f'/proc/{self.p.pid}/exe').read_bytes()).digest()==hashlib.sha256(binary.read_bytes()).digest()
        except BaseException:
            self.stop()
            raise
    def stop(self):
        if self.p.poll() is None: self.p.kill()
        self.p.wait(timeout=10)
        self.p.stdout.close()
        self.p.stderr.close()
    def __enter__(self): return self
    def __exit__(self,*_): self.stop()

def unpack_wal(path):
    b = path.read_bytes()
    assert b.startswith(b'NZSTATE1')
    offset, records = 8, []
    while len(b)-offset >= 20:
        n, inv, crc = struct.unpack_from('<QQI',b,offset)
        assert inv ^ n == 2**64-1
        body = b[offset+20:offset+20+n]
        if len(body)!=n: break
        assert zlib.crc32(body)==crc
        records.append(body)
        offset += n+20
    return records, len(b)-offset, hashlib.sha256(b).hexdigest()

def small_operations(payload):
    pos = 0
    def number():
        nonlocal pos
        acc, shift = 0, 0
        while True:
            v = payload[pos]; pos += 1
            acc |= (v&127)<<shift
            if v<128: return acc
            shift+=7
    def vec():
        nonlocal pos
        n=number(); ans=payload[pos:pos+n]; pos+=n; return ans
    result=[]
    for _ in range(number()):
        tag=number(); key=vec()
        if tag==1: result.append(('delete',key))
        else:
            assert tag==0
            value=vec(); assert number()==0
            result.append(('put',key,value))
    assert pos==len(payload)
    return result

A=b'long-a-00000001';B=b'long-b-00000002';Z=b'long-absent-00000003'
def recovery(binary,shim,area,op,mode):
    with tempfile.TemporaryDirectory(dir=area) as t:
        base=Path(t); db=base/'data'; wal=db/'state.wal'
        ev,arm,rel=(base/name for name in ('events','armed','release'))
        env=dict(os.environ,LD_PRELOAD=str(shim),G1_MODE=('hold-before' if mode=='kill-before' else mode),
                 G1_WAL=str(wal),G1_ARM=str(arm),G1_EVENT=str(ev),G1_RELEASE=str(rel))
        observed=[]
        socket_was_quiet=None
        with Server(binary,db,env) as srv, Peer(srv.port) as p:
            assert p.call('MSET',A,'oldA',B,'oldB','guard','keep')=='+OK'
            for k in (A,B):assert p.call('PEXPIREAT',k,4102444800000)==1
            before=unpack_wal(wal)
            arm.touch()
            put=op=='MSET'
            request = frame('MSET',B,'ignored',A,'newA',B,'newB') if put else frame('DEL',B,A,B,Z)
            good=mode=='hold-before'
            suffix=frame('MGET',A,B) if good else frame('SET','suffix','MUST-NOT-EXECUTE')
            p.sock.sendall(request+suffix)
            deadline=time.monotonic()+15
            while not ev.exists() or not ev.stat().st_size:
                if time.monotonic()>deadline:raise RuntimeError('required syscall was never reached')
                time.sleep(.001)
            if mode in ('hold-before','kill-before','kill-after'):
                socket_was_quiet=not select.select([p.sock],[],[],.04)[0]
                assert socket_was_quiet
            if good:
                rel.touch()
                assert decode(p.f)==('+OK' if put else 2)
                values=decode(p.f)
                assert values==([b'newA',b'newB'] if put else [None,None])
                observed=['ACK','complete suffix read']
            elif mode in ('short','error-after'):
                msg=decode(p.f)
                assert msg.startswith('-MISCONF') and decode(p.f)=='EOF',msg
                observed=[msg,'EOF']
            events=ev.read_text().splitlines()
        prior=unpack_wal(wal)
        with Server(binary,db) as srv, Peer(srv.port) as p:
            state=p.call('MGET',A,B,'guard','suffix')
            assert state[2:]==[b'keep',None]
            old=state[:2]==[b'oldA',b'oldB']
            new=state[:2]==([b'newA',b'newB'] if put else [None,None])
            assert old or new
            if mode=='short': assert old
            if mode in ('hold-before','error-after','kill-after'): assert new
            ttl=[p.call('PTTL',k) for k in (A,B)]
            assert (all(x>0 for x in ttl) if old else ttl==([-1,-1] if put else [-2,-2]))
            after=unpack_wal(wal)
            assert after[0][:len(before[0])]==before[0] and after[1]==0
            if new:
                assert len(after[0])==len(before[0])+1
                expected=[('put',A,b'newA'),('put',B,b'newB')] if put else [('delete',k) for k in (A,B,Z)]
                assert sorted(small_operations(after[0][-1]))==sorted(expected)
            else:assert after[0]==before[0]
            if mode=='short':assert prior[1]>0 and 'partial-payload' in events
            if mode in ('error-after','kill-after','hold-before'):assert events.count('real-sync-ok')==1
            assert p.call('SET','post-open','ok')=='+OK'
        return dict(command=op,cut=mode,events=events,wire=observed,quiet_at_hold=socket_was_quiet,
                    recovered='old' if old else 'new',keys=[v.hex() if v is not None else None for v in state],
                    ttl_ms=ttl,wal=[dict(complete=len(x[0]),tail=x[1],sha256=x[2]) for x in (before,prior,after)])

def ordinary(binary,area,mode):
    with tempfile.TemporaryDirectory(dir=area) as tmp:
        data=Path(tmp) if mode=='sync' else None
        with Server(binary,data) as srv, Peer(srv.port) as p:
            for key in [b'',b'\0\xff']:
                assert p.call('SET',key,b'old','PX',600000)=='+OK'
            assert p.call('MSET',b'',b'a',b'\0\xff',b'v1',b'\0\xff',b'\0\xff',b'',b'')=='+OK'
            assert p.call('MGET',b'\0\xff',b'',b'\0\xff','missing')==[b'\0\xff',b'',b'\0\xff',None]
            assert [p.call('TTL',k) for k in (b'',b'\0\xff')]==[-1,-1]
            keys=[f'k{i}'.encode() for i in range(31)]
            pairs=[v for i,k in enumerate(keys) for v in (k,bytes([i]))]
            assert p.call('MSET',*pairs)=='+OK'
            before=unpack_wal(data/'state.wal')[2] if data else None
            assert p.call('MSET',keys[0],'bad','unpaired').startswith('-')
            for args in [('MSET',*pairs,'extra','bad'),('DEL',*([keys[0]]*64))]:
                with Peer(srv.port) as q: assert q.call(*args).startswith('-')
            if data: assert unpack_wal(data/'state.wal')[2]==before
            assert p.call('MGET',*keys)==[bytes([i]) for i in range(31)]
            assert p.call('DEL',*(keys+keys+[b'absent']))==31
            assert p.call('DEL',*keys)==0
            domain=[f'snap-{i}'.encode() for i in range(16)]
            for k in domain: assert p.call('SET',k,'zero')=='+OK'
            start=threading.Barrier(4)
            def write():
                with Peer(srv.port) as w:
                    start.wait()
                    for gen in range(1,97):
                        vals=[x for k in reversed(domain) for x in (k,str(gen))]
                        assert w.call('MSET',*vals)=='+OK'
                        if gen%3==0: assert w.call('DEL',*domain)==16
            def read():
                seen=set()
                with Peer(srv.port) as q:
                    start.wait()
                    for _ in range(320):
                        values=q.call('MGET',*domain,domain[0])
                        assert len(values)==17 and len(set(values))==1
                        seen.add(values[0])
                return len(seen)
            with ThreadPoolExecutor(max_workers=4) as ex:
                writer=ex.submit(write); readers=[ex.submit(read) for _ in range(3)]
                writer.result(); diversity=[f.result() for f in readers]
            assert p.call('MGET',*domain)==[None]*16
        if data:
            with Server(binary,data) as s, Peer(s.port) as q:
                assert q.call('MGET',b'\0\xff',b'',*keys,*domain)==[b'\0\xff',b'']+[None]*47
        return dict(mode=mode,read_snapshots=960,distinct_snapshots_per_reader=diversity,
                    generations=96,atomic_deletes=32,checked_bounds='31 pairs, 32 pairs rejected, 63 keys, 64 keys rejected',after_restart_checked=bool(data))

if __name__=='__main__':
    ap=argparse.ArgumentParser(description=__doc__)
    for key in ('service','shim','data_root'): ap.add_argument(key,type=Path)
    a=ap.parse_args()
    results=dict(service_sha256=hashlib.sha256(a.service.read_bytes()).hexdigest(),
                 shim_sha256=hashlib.sha256(a.shim.read_bytes()).hexdigest(),
                 filesystem=subprocess.check_output(['findmnt','-T',a.data_root,'-no','SOURCE,FSTYPE,OPTIONS'],text=True).strip(),
                 ordinary=[ordinary(a.service,a.data_root,m) for m in ('memory','sync')],faults=[])
    for op in ('MSET','DEL'):
        for cut in ('short','error-after','kill-before','kill-after','hold-before'):
            results['faults'].append(recovery(a.service,a.shim,a.data_root,op,cut))
    print(json.dumps(results,indent=2))
