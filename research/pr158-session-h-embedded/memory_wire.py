"""External state oracle for the default server, not a performance measurement."""
import concurrent.futures as cf
import contextlib
import json
import socket
import subprocess
import sys
import threading

def reply(f):
    h = f.readline()
    assert h.endswith(b'\r\n'), h
    tag, data = h[:1], h[1:-2]
    if tag in (b'+', b'-'):
        return h[:-2]
    if tag == b':':
        return int(data)
    if tag == b'$':
        if data == b'-1':
            return None
        v = f.read(int(data))
        assert len(v) == int(data) and f.read(2) == b'\r\n'
        return v
    assert tag == b'*', h
    return [reply(f) for _ in range(int(data))] if data != b'-1' else None

@contextlib.contextmanager
def connect(addr):
    host, port = addr.split(':')
    with socket.create_connection((host, int(port)), timeout=15) as s, s.makefile('rb') as f:
        def call(*args):
            blob = [x if isinstance(x, bytes) else str(x).encode() for x in args]
            s.sendall(b'*%d\r\n' % len(blob) +
                      b''.join(b'$%d\r\n%s\r\n' % (len(v), v) for v in blob))
            return reply(f)
        yield call

def check(arm):
    with subprocess.Popen([arm+'/target-builtin/release/nazo-state-server', '127.0.0.1:0','128'],
                          stdout=subprocess.PIPE, text=True) as proc:
        try:
            addr = proc.stdout.readline().strip()
            with connect(addr) as q, connect(addr) as other:
                def stats():
                    a = q('MEMORY', 'STATS')
                    m = dict(zip(a[::2], a[1::2]))
                    assert m[b'peak.allocated'] >= m[b'total.allocated'] >= m[b'dataset.bytes']
                    return m
                initial = stats()
                def cfg(*args):
                    v = q('CONFIG','SET',*args)
                    assert v == b'+OK', (args, v)
                cfg('maxmemory-policy','allkeys-lfu','lfu-log-factor',0,'lfu-decay-time',0)
                assert q('SET','x',b'b'*64) == b'+OK'
                assert q('OBJECT','FREQ','x') == 5
                assert q('WATCH','x') == b'+OK'
                watched = q('OBJECT','FREQ','x')
                assert watched == 6  # Existing WATCH observes the predecessor.
                assert other('SET','x',b'a'*64) == b'+OK'
                rewritten = q('OBJECT','FREQ','x')
                assert rewritten == watched + 1
                assert q('MULTI') == b'+OK' and q('GET','x') == b'+QUEUED'
                assert q('EXEC') is None
                assert q('GET','x') == b'a'*64
                cfg('maxmemory-policy','noeviction','maxmemory',1)
                denied = q('SET','x','bad')
                assert denied.startswith(b'-OOM') and q('GET','x') == b'a'*64, denied
                cfg('maxmemory',0)
                assert q('DEL','x') == 1
                start = threading.Barrier(5)
                def worker(i):
                    owned = {}
                    with connect(addr) as w:
                        start.wait(10)
                        for j in range(304):
                            key = bytes((i+1,j%19))+b'\0k'
                            value = bytes([i,j%256])*[0,16,32,33,55,1024][j%6]
                            assert w('SET',key,value) == b'+OK'
                            owned[key] = value
                            if j%17 == 0:
                                assert w('GETDEL',key) == owned.pop(key)
                    return owned
                with cf.ThreadPoolExecutor(max_workers=4) as pool:
                    jobs = [pool.submit(worker,i) for i in range(4)]
                    start.wait(10)
                    for _ in range(3):
                        for policy in ('allkeys-lrm','allkeys-lfu','allkeys-lru','noeviction'):
                            cfg('maxmemory-policy',policy,'maxmemory',64*1024*1024 if policy != 'noeviction' else 0)
                    values = {k:v for job in jobs for k,v in job.result().items()}
                assert all(q('GET',k)==v for k,v in values.items())
                after = stats()
                assert after[b'keys.count'] == len(values)
                # Only the value length changes. Physical key encoding stays opaque.
                for k in values:
                    assert q('SET',k,b'') == b'+OK'
                empty = stats()
                delta = after[b'dataset.bytes']-empty[b'dataset.bytes']
                assert delta == sum(map(len, values.values())), (delta,sum(map(len, values.values())))
                assert q('DEL',*values) == len(values)
                final = stats()
                assert final[b'keys.count'] == 0 and final[b'dataset.bytes'] == initial[b'dataset.bytes']
                print(json.dumps(dict(arm=arm,watch_lfu=watched,rewrite_lfu=rewritten,watch_aborted=True,denied=denied.decode(),
                                      commands_set=1216,live=len(values),delta=delta,
                                      final_payload=final[b'dataset.bytes'],final_keys=0)),flush=True)
        finally:
            proc.terminate()
            proc.wait(5)

if __name__ == '__main__':
    for a in sys.argv[1:]:
        check(a)
