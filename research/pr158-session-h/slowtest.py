"""One changed cold function. AB/BA trials include synchronous reclamation."""
import json,os,socket,subprocess as sp,random,sys
from run import run
from wirecheck import read

def force(addr,stack):
    host,port=addr.split(':')
    with socket.create_connection((host,int(port)),timeout=4) as sock:
        sock.sendall(b"CONFIG SET slowlog-log-slower-than 0\r\n")
        assert read(sock.makefile('rb'))==b'+OK'

def verify(arm):
    s=sp.Popen(['bin/'+arm,'127.0.0.1:0','128'],stdout=sp.PIPE,text=True,preexec_fn=lambda:os.sched_setaffinity(0,{32,34,36,38}))
    try:
        host,port=s.stdout.readline().strip().split(':')
        with socket.create_connection((host,int(port)),timeout=4) as sock,sock.makefile('rb') as f:
            def call(*args):
                args=[a if isinstance(a,bytes) else str(a).encode() for a in args]
                sock.sendall(b'*%d\r\n'%len(args)+b''.join(b'$%d\r\n'%len(a)+a+b'\r\n' for a in args))
                return read(f)
            for cap in (3,1,0,4):
                assert call('CONFIG','SET','slowlog-max-len',cap)==b'+OK'
                assert call('CONFIG','SET','slowlog-log-slower-than',0)==b'+OK'
                assert call('SLOWLOG','RESET')==b'+OK'
                for i in range(12):assert call('SET','k',bytes([i,0,13,10]))==b'+OK'
                entries=call('SLOWLOG','GET',-1)
                assert len(entries)==cap,(cap,len(entries))
                assert [e[3][2] for e in entries]==[bytes([i,0,13,10]) for i in range(11,11-cap,-1)]
                assert [e[0] for e in entries]==sorted((e[0] for e in entries),reverse=True)
        print(arm,'bounded resize/overwrite/order/binary ok',file=sys.stderr)
    finally:
        s.terminate()
        s.wait(timeout=5)
for a in ('joined','logleaf'):verify(a)
rng=random.Random(158655)
panel=[('get',16,16,64,40),('mix',16,16,64,40),('mget',16,16,64,24),('set',16,16,64,32),('get',16,4,64,48),('get',16,16,64,16)]
for r in range(6):
    for cell in rng.sample(panel,len(panel)):
        forced=cell[-1] in (48,16)
        with open('slow-forced.jsonl' if forced else 'slow-stock.jsonl','a') as f:
            import contextlib
            with contextlib.redirect_stdout(f):
                for arm in (['joined','logleaf'] if r%2==0 else ['logleaf','joined']):
                    run(arm,cell,r,setup=force if forced else None)
