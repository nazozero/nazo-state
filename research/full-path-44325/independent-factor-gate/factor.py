from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory
import concurrent.futures, hashlib, json, os, socket, subprocess, time, sys
ROOT = Path(__file__).resolve().parent
ARMS = ['main-a', 'counter', 'decoder', 'integrated', 'main-b']
def pin(spec): return ['taskset', '-c', spec]
@contextmanager
def server(arm, mode=None, directory=None):
    cmd = pin('0-3') + [str(ROOT / arm), '127.0.0.1:0', '64']
    if mode:
        cmd += [str(directory), mode]
    start = time.perf_counter_ns()
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, text=True) as p:
        try:
            endpoint = p.stdout.readline().strip()
            assert endpoint.startswith('127.0.0.1:'), endpoint
            yield p, int(endpoint.rsplit(':',1)[1]), start
        finally:
            p.kill()
            p.wait(timeout=10)
def rotated(arms, r):
    i = r // 2 % len(arms)
    order = arms[i:]+arms[:i]
    return order if r % 2 == 0 else list(reversed(order))
def req(*args):
    return b'*%d\r\n'%len(args)+b''.join(b'$%d\r\n'%len(a)+a+b'\r\n' for a in args)
def peer(port): return socket.create_connection(('127.0.0.1',port),timeout=20)
def ticks(pid):
    f=Path(f'/proc/{pid}/stat').read_text().rsplit(')',1)[1].split()
    return int(f[11])+int(f[12])
def wire():
    with (ROOT/'wire.jsonl').open('x',buffering=1) as log:
        for r in range(6):
            for op in ('GET','SETEX','INCR'):
                for arm in rotated(ARMS,r):
                    with server(arm) as (p,port,_):
                        raw=subprocess.check_output(pin('4-7')+[str(ROOT/'hot'),str(port),str(p.pid),op,str(621703+r)],timeout=100).split()
                    assert raw[0]==b'OK'
                    keys='ops wall_ns client_cpu_ns server_cpu_ns server_pss_kib server_rss_kib client_pss_kib client_rss_kib samples p50_ns p95_ns p99_ns p999_ns'.split()
                    row=dict(zip(keys,map(int,raw[1:]),strict=True))
                    assert row['ops']==row['samples']==131072
                    print(json.dumps(dict(round=r,arm=arm,op=op,**row)),file=log)
def value(i,w):
    return (i.to_bytes(8,'little')+bytes(range(256))*((w+255)//256))[:w]
def parts(items,n):
    for i in range(0,len(items),n): yield items[i:i+n]
def sha(path):
    with path.open('rb') as f: return hashlib.file_digest(f,'sha256').hexdigest()
def expect(c,rx,k,v):
    c.sendall(req(b'GET',k))
    assert rx.readline()==b'$%d\r\n'%len(v)
    assert rx.read(len(v))==v and rx.read(2)==b'\r\n'
def recovery():
    with (ROOT/'reopen.jsonl').open('x',buffering=1) as log, TemporaryDirectory(dir=ROOT) as tmp:
        for width,count in [(64,8192),(16384,4096),(524288,128)]:
            directory=Path(tmp)/str(width)
            directory.mkdir()
            items=[(b'r'+i.to_bytes(4,'little'),value(i,width)) for i in range(count)]
            with server('main-a','write',directory) as (_,port,_), peer(port) as c, c.makefile('rb') as rx:
                for pack in parts(items,min(16,1048576//width)):
                    c.sendall(b''.join(req(b'SET',k,v) for k,v in pack))
                    assert rx.read(5*len(pack))==b'+OK\r\n'*len(pack)
                c.sendall(req(b'NZSYNC'))
                assert rx.readline()==b'+OK\r\n'
            wal=directory/'state.wal'
            digest=sha(wal)
            for mode in ('write','sync'):
                for r in range(6):
                    for arm in rotated(['main-a','decoder','integrated','main-b'],r):
                        assert sha(wal)==digest
                        with server(arm,mode,directory) as (p,port,start), peer(port) as c, c.makefile('rb') as rx:
                            c.sendall(req(b'PING'))
                            assert rx.readline()==b'+PONG\r\n'
                            elapsed=time.perf_counter_ns()-start
                            cpu=ticks(p.pid)
                            for pack in parts(items,32):
                                c.sendall(b''.join(req(b'GET',k) for k,_ in pack))
                                for _,v in pack:
                                    assert rx.readline()==b'$%d\r\n'%width
                                    assert rx.read(width)==v and rx.read(2)==b'\r\n'
                        assert sha(wal)==digest
                        print(json.dumps(dict(width=width,keys=count,mode=mode,round=r,arm=arm,ready_ns=elapsed,cpu_ticks=cpu,wal_sha256=digest)),file=log)
def sync_write():
    with (ROOT/'sync.jsonl').open('x',buffering=1) as log:
        for r in range(6):
            for width in (64,16384):
                vals=[value(i,width) for i in range(256)]
                for arm in rotated(ARMS,r):
                    with TemporaryDirectory(dir=ROOT) as tmp:
                        with server(arm,'sync',tmp) as (p,port,_):
                            start=time.perf_counter_ns(); cpu=ticks(p.pid)
                            def writer(i):
                                with peer(port) as c, c.makefile('rb') as rx:
                                    times=[]; k=b'k'+bytes([i])
                                    for v in vals:
                                        begin=time.perf_counter_ns()
                                        c.sendall(req(b'SET',k,v))
                                        assert rx.readline()==b'+OK\r\n'
                                        times.append(time.perf_counter_ns()-begin)
                                    return times
                            with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
                                times=sorted(x for v in pool.map(writer,range(4)) for x in v)
                            elapsed=time.perf_counter_ns()-start
                            cpu=ticks(p.pid)-cpu
                        with server(arm,'sync',tmp) as (_,port,_), peer(port) as c, c.makefile('rb') as rx:
                            for i in range(4): expect(c,rx,b'k'+bytes([i]),vals[-1])
                        print(json.dumps(dict(round=r,arm=arm,ops=len(times),width=width,wall_ns=elapsed,server_cpu_ticks=cpu,p99_ns=times[-11],reopened_keys=4)),file=log)
if __name__=='__main__':
    os.sched_setaffinity(0,{4,5,6,7})
    for f in sys.argv[1:]: {'wire':wire,'recovery':recovery,'sync':sync_write}[f]()
