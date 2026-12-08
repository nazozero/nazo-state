"""Independent whole-image versus compact WAL differential over temporal prefixes."""
import os, random, socket, struct, subprocess, tempfile, time, zlib
from pathlib import Path
from contextlib import contextmanager
from itertools import islice

# Time categories vary relative to a real restart wall. All commands are valid in
# a prior writable time before the oldest finite category.
def vi(n):
    if n<128:return bytes([n])
    return bytes([(n&127)|128])+vi(n>>7)
def blob(x):return vi(len(x))+x
def absolute(t,cut):return vi(NOW + (t-cut)*3600)+vi(0)
def expiry(t,cut):return b'\x00' if t is None else b'\x01'+absolute(t,cut)
def put(k,v,t,cut):return b'\x00'+blob(k)+blob(v)+expiry(t,cut)
def frame(f,ops):
    p=vi(len(ops))+b''.join(ops)
    f.write(struct.pack('<QQI',len(p),~len(p)&((1<<64)-1),zlib.crc32(p))+p)
def wire(*args):
    return b'*%d\r\n'%len(args)+b''.join(b'$%d\r\n'%len(x)+x+b'\r\n' for x in args)
@contextmanager
def server(exe,dir):
    p=subprocess.Popen([exe,'127.0.0.1:0','2',str(dir),'write'],stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    try:
        line=p.stdout.readline()
        if not line:raise RuntimeError(p.stderr.read().decode())
        with socket.create_connection(('127.0.0.1',int(line.strip().split(b':')[-1])),30) as sock,sock.makefile('rb') as f:
            yield sock,f
    finally:p.kill();p.wait()
def read(sock, f, keys):
    sock.sendall(b''.join(wire(b'GET',k)+wire(b'PTTL',k) for k in keys))
    for k in keys:
        n=int(f.readline()[1:]); value=None if n<0 else f.read(n)
        if n>=0:assert f.read(2)==b'\r\n'
        left=int(f.readline()[1:]); yield value,left

N=512
STEPS=14
NOW=int(time.time())
KEYS=[f'key{i:03}'.encode() for i in range(N)]
def generate(root,cut,prefix,partial):
    rng=random.Random(429362)
    state={};tags=[0]*6
    full=(root/'full'/'state.wal').open('wb');compact=(root/'compact'/'state.wal').open('wb')
    with full,compact:
        for f in (full,compact):f.write(b'NZSTATE1')
        for step in range(prefix):
            batch=[];ref=[]
            for i,k in enumerate(KEYS):
                old=state.get(k)
                event=(0 if step==0 else rng.randrange(12))
                if event<3:
                    length=rng.choice([0,1,3,17,128,1024,4097])
                    if i%113==0 and event==0:length=65536+(step%3)-1
                    body=bytes([(i+step)%249])*length
                    t=rng.choice([None,1,2,3,4,5])
                    fullop=op=put(k,body,t,cut);new=(body,t)
                elif event==3:
                    fullop=op=b'\x01'+blob(k);new=None
                elif old is not None:
                    body,prev=old
                    if event<9 or not body:
                        t=rng.choice([None,1,2,3,4,5])
                        fixed=not ((i+step)%5==0)
                        safe=t is not None and (prev is None or (fixed and t<=prev))
                        op=(b'\x02'+blob(k)+absolute(t,cut) if safe else b'\x05'+blob(k)+vi(len(body))+expiry(t,cut))
                        new=(body,t)
                    else:
                        start=rng.randrange(len(body));width=rng.randint(0,min(16,len(body)-start))
                        delta=bytes([step])*width;body=body[:start]+delta+body[start+width:]
                        t=prev
                        op=(b'\x03'+blob(k)+vi(start)+blob(delta) if t is None else b'\x04'+blob(k)+vi(start)+absolute(t,cut)+blob(delta))
                        new=(body,t)
                    fullop=put(k,*new,cut)
                else:continue
                tags[op[0]]+=1
                if new is None: state.pop(k,None)
                else: state[k]=new
                batch.append(op);ref.append(fullop)
                if len(batch)==13:
                    frame(compact,batch);frame(full,ref);batch.clear();ref.clear()
            if batch:frame(compact,batch);frame(full,ref)
        if partial:
            for f in [full,compact]:
                f.write(struct.pack('<QQI',100,~100&((1<<64)-1),0)+b'\x01\x00')
    return state,tags

def main(old,cand):
    total=0;counts=[0]*6
    for cut in [0,1,2,3,4,5,6]:
        for prefix in [1,4,8,11,14]:
            with tempfile.TemporaryDirectory() as d:
                root=Path(d);(root/'compact').mkdir();(root/'full').mkdir()
                state,tags=generate(root,cut,prefix,(cut+prefix)%2==0)
                counts=[a+b for a,b in zip(counts,tags)]
                with server(old,root/'full') as legacy,server(cand,root/'compact') as tight:
                    for j in range(0,N,32):
                        keys=KEYS[j:j+32]
                        for k,(v0,t0),(v1,t1) in zip(keys,read(*legacy,keys),read(*tight,keys)):
                            row=state.get(k)
                            want=None if row is None or (row[1] is not None and row[1]<=cut) else row[0]
                            assert v0==v1==want,(cut,prefix,k)
                            if t0==-1 or t0==-2:assert t0==t1
                            else:assert t1>=0 and abs(t0-t1)<5000
                            total+=1
    print("wall cutoffs=7 history prefixes=5 keys=512 checked rows=",total,"tag observations=",counts)
if __name__=='__main__':
    import sys
    main(*sys.argv[1:])
