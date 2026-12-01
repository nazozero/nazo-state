"""Real TCP slow-reader control. Pass a release service ELF. No injected sleep in the server."""
import json
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

def frame(*args): return b'*%d\r\n'%len(args)+b''.join(b'$%d\r\n'%len(a)+a+b'\r\n' for a in args)
def get(port,*args):
    with socket.create_connection(('127.0.0.1',port),3) as s:
        s.sendall(frame(*args))
        with s.makefile('rb') as r:
            h=r.readline()
            return h+(r.read(int(h[1:-2])+2) if h.startswith(b'$') and not h.startswith(b'$-') else b'')
def queue(port,peer):
    for row in Path('/proc/net/tcp').read_text().splitlines()[1:]:
        f=row.split()
        if int(f[1].split(':')[1],16)==port and int(f[2].split(':')[1],16)==peer:
            return int(f[4].split(':')[0],16)
    return 0
def start(mode,path):
    p=subprocess.Popen([sys.argv[1],'127.0.0.1:0','16']+([path] if mode=='sync' else []),stdout=subprocess.PIPE,stderr=subprocess.DEVNULL)
    return p,int(p.stdout.readline().rsplit(b':',1)[1])
rows=[]
for mode in ['memory','sync']:
    for disconnect in [False,True]:
        with tempfile.TemporaryDirectory() as path:
            p,port=start(mode,path)
            try:
                value=b'abcdefgh'*(32768)
                assert get(port,b'SET',b'bulk',value)==b'+OK\r\n'
                with socket.socket() as slow:
                    slow.setsockopt(socket.SOL_SOCKET,socket.SO_RCVBUF,32768)
                    slow.settimeout(8);slow.connect(('127.0.0.1',port))
                    slow.sendall((b'\r\n'+frame(b'GET',b'bulk'))*32 + b'\r\n'+frame(b'SET',b'after',b'yes'))
                    deadline=time.monotonic()+3
                    while time.monotonic()<deadline:
                        queued=queue(port,slow.getsockname()[1])
                        if queued>=262144: break
                        time.sleep(.002)
                    assert queued>=262144
                    time.sleep(.1)
                    assert get(port,b'PING')==b'+PONG\r\n'
                    assert get(port,b'GET',b'after')==b'$-1\r\n'
                    if not disconnect:
                        with slow.makefile('rb') as r:
                            for i in range(32):
                                assert r.readline()==b'$262144\r\n' and r.read(len(value)+2)==value+b'\r\n'
                            assert r.readline()==b'+OK\r\n'
                if disconnect:
                    time.sleep(.1)
                expected=b'$-1\r\n' if disconnect else b'$3\r\nyes\r\n'
                assert get(port,b'GET',b'after')==expected
            finally:
                p.kill();p.wait()
            if mode=='sync':
                p,port=start(mode,path)
                try: assert get(port,b'GET',b'after')==expected
                finally:p.kill();p.wait()
            rows.append(dict(mode=mode,disconnect=disconnect,server_kernel_tx_queue_bytes=queued,independent_ping=True,suffix_absent_before_drain=True,bulk_replies_checked=0 if disconnect else 32,suffix_committed=not disconnect,reopened=mode=='sync'))
print(json.dumps(rows,indent=2))
