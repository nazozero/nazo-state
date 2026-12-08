"""Open a legitimate compact WAL with many obsolete large versions of its final rescued keys."""
import csv, socket, struct, subprocess, sys, tempfile, time, zlib
from pathlib import Path

def vi(n):
    return bytes([n]) if n < 128 else bytes([(n&127)|128])+vi(n>>7)

def length(b):
    return vi(len(b))+b

def stamp(t):
    return b'\x01'+vi(t)+b'\x00' if t is not None else b'\x00'

def build(path, n, size, compact):
    def add(p):
        f.write(struct.pack('<QQI',len(p),len(p)^((1<<64)-1),zlib.crc32(p))); f.write(p)
    keys=[f'{i:06}'.encode() for i in range(n)]
    val=b'X'*size
    with path.open('wb') as f:
        f.write(b'NZSTATE1')
        for k in keys:
            add(b'\x01\x00'+length(k)+length(val)+stamp(1700000000))
        for k in keys:
            add(b'\x01\x01'+length(k))
        for k in keys:
            add(b'\x01\x00'+length(k)+length(b'Z')+stamp(1700000010))
        for k in keys:
            add((b'\x01\x05'+length(k)+vi(1)+stamp(None)) if compact else
                (b'\x01\x00'+length(k)+length(b'Z')+stamp(None)))
    return keys

def probe(exe, root, keys):
    then=time.perf_counter_ns()
    p=subprocess.Popen([exe,'127.0.0.1:0','2',str(root),'write'],stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    try:
        l=p.stdout.readline(); t=time.perf_counter_ns()-then
        if not l:raise RuntimeError(p.stderr.read().decode())
        rss=int(next(x for x in Path(f'/proc/{p.pid}/status').read_text().splitlines() if x.startswith('VmHWM:')).split()[1])
        with socket.create_connection(('127.0.0.1',int(l.strip().split(b':')[-1])),5) as s,s.makefile('rb') as f:
            for k in keys:
                s.sendall(b'*2\r\n$3\r\nGET\r\n$6\r\n'+k+b'\r\n')
                assert f.readline()==b'$1\r\n' and f.read(3)==b'Z\r\n'
        return round(t/1e6,2),rss
    finally:
        p.kill();p.wait()

if __name__=='__main__':
    exe,volume,out=sys.argv[1:]
    with open(out,'w') as f:
        w=csv.writer(f);w.writerow(['round','history','keys','obsolete_value_bytes','bytes','open_ms','peak_kib'])
        for i in range(3):
            for compact in ([False,True] if i%2==0 else [True,False]):
                with tempfile.TemporaryDirectory(dir=volume) as tmp:
                    root=Path(tmp);p=root/'state.wal';keys=build(p,128,524288,compact)
                    w.writerow([i+1,'renew' if compact else 'full',128,524288,p.stat().st_size,*probe(exe,root,keys)]);f.flush()
