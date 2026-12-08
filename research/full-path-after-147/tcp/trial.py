"""Verify RESP replies, compare alternating processes, and count allocator calls separately."""
import csv
import hashlib
import io
import math
import os
from pathlib import Path
import signal
import socket
import statistics
import struct
import subprocess
import sys
import tempfile
import threading
import time

BASE, HEAD, ROOT = sys.argv[1:4]
ROOT = Path(ROOT)
ROOT.mkdir(exist_ok=True)
CPUS = sorted(os.sched_getaffinity(0))
CLIENT = CPUS[-1]
SERVER = CPUS[:-1] or CPUS
os.sched_setaffinity(0, {CLIENT})


def enc(*args):
    return b'*%d\r\n' % len(args) + b''.join(b'$%d\r\n' % len(a) + a + b'\r\n' for a in args)


def bulk(value):
    return b'$%d\r\n' % len(value) + value + b'\r\n'


class Service:
    def __init__(self, exe, db, mode, cpus, alloc=False):
        opts = [] if mode == 'memory' else [str(db), mode]
        env = dict(os.environ)
        if alloc:
            env.update(LD_PRELOAD=str(ROOT/'count.so'), NZ_ALLOC_FILE=str(db/'alloc'))
        self.p = subprocess.Popen(['taskset', '-c', ','.join(map(str, cpus)), exe,
                                   '127.0.0.1:0', '8', *opts], env=env, stdout=subprocess.PIPE)
        self.port = int(self.p.stdout.readline().rsplit(b':', 1)[-1])
        self.socket, self.reader = self.open()

    def open(self):
        s = socket.create_connection(('127.0.0.1', self.port), timeout=20)
        s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        return s, s.makefile('rb', 65536)

    def query(self, wire, expected):
        self.socket.sendall(wire)
        reply = self.reader.read(len(expected))
        assert reply == expected, (len(expected), len(reply), reply[:80], expected[:80])

    def cpu(self):
        return time.clock_gettime_ns((~self.p.pid << 3) | 2)

    def pss(self):
        return int(next(l for l in Path(f'/proc/{self.p.pid}/smaps_rollup').read_text().splitlines()
                        if l.startswith('Pss:')).split()[1])

    def close(self):
        self.reader.close()
        self.socket.close()
        self.p.kill()
        self.p.wait()
        self.p.stdout.close()


def summarize(times, wall, cpu, ops, pss):
    return [ops*1e9/wall, cpu/ops, sorted(times)[math.ceil(.99*len(times))-1]/1000, pss]


def shared(service, loops):
    depth, clients = 32, 4
    returned, latency, errors = [], [], []
    sockets = [service.open() for _ in range(clients)]
    ready = threading.Barrier(clients + 1)
    request = enc(b'INCR', b'shared')*depth

    def worker(s, reader):
        values, times = [], []
        try:
            ready.wait()
            for _ in range(loops):
                start = time.monotonic_ns()
                s.sendall(request)
                for _ in range(depth):
                    line = reader.readline()
                    assert line.startswith(b':') and line.endswith(b'\r\n'), line
                    values.append(int(line[1:]))
                times.append(time.monotonic_ns()-start)
            returned.extend(values)
            latency.extend(times)
        except BaseException as exc:
            errors.append(exc)
        finally:
            reader.close()
            s.close()

    workers = [threading.Thread(target=worker, args=pair) for pair in sockets]
    for thread in workers:
        thread.start()
    pss = service.pss()
    start, cpu = time.monotonic_ns(), service.cpu()
    ready.wait()
    for thread in workers:
        thread.join()
    elapsed, cpu = time.monotonic_ns()-start, service.cpu()-cpu
    total = depth*clients*loops
    assert not errors, errors
    assert sorted(returned) == list(range(1, total+1))
    service.query(enc(b'GET',b'shared'),bulk(str(total).encode()))
    return summarize(latency,elapsed,cpu,total,pss)


def sequence(shape, loops):
    if shape.startswith('incr'):
        depth = int(shape[4:])
        wire = enc(b'INCR', b'shared')*depth
        expected = [b''.join(b':%d\r\n'%v for v in range(i*depth+1,(i+1)*depth+1))
                    for i in range(loops)]
        return depth, lambda svc, i:svc.query(wire,expected[i]), (b'shared',bulk(str(depth*loops).encode()))
    if shape in ['del512','getdel512']:
        count = 8
        keys = [f'large-{k}'.encode() for k in range(count)]
        values = [bytes([k])*524288 for k in range(count)]
        put = b''.join(enc(b'SET',k,v) for k,v in zip(keys,values))
        take = b''.join(enc(b'DEL' if shape=='del512' else b'GETDEL',k) for k in keys)
        expect = b':1\r\n'*count if shape=='del512' else b''.join(map(bulk,values))
        def exchange(svc, i):
            svc.query(put,b'+OK\r\n'*count)
            svc.query(take,expect)
        return count,exchange,(keys[-1],b'$-1\r\n')
    commands = [(b'SET',b'a',b'long-value'),(b'GET',b'a'),(b'GETSET',b'a',b'9'),
                (b'INCR',b'a'),(b'DECRBY',b'a',b'3'),(b'SET',b'b',b'hello'),
                (b'EXISTS',b'b',b'a',b'a'),(b'MGET',b'b',b'a',b'b'),(b'GETDEL',b'b'),
                (b'DEL',b'a',b'a',b'c')]
    replies = [b'+OK\r\n',bulk(b'long-value'),bulk(b'long-value'),b':10\r\n',b':7\r\n',
               b'+OK\r\n',b':3\r\n',enc(b'hello',b'7',b'hello'),bulk(b'hello'),b':1\r\n']
    wire, expect = b''.join(enc(*c) for c in commands)*2, b''.join(replies)*2
    return len(commands)*2, lambda svc,i:svc.query(wire,expect), (b'a',b'$-1\r\n')


def snapshot(svc, path):
    size = path.stat().st_size
    os.kill(svc.p.pid,signal.SIGUSR1)
    deadline = time.monotonic()+3
    while path.stat().st_size<size+24:
        assert time.monotonic()<deadline
        time.sleep(.001)
    return struct.unpack_from('=QQQ',path.read_bytes(),size)


def run(binary, mode, shape, loops, cpus, alloc=False):
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        db=Path(tmp)
        service=Service(binary, db, mode, cpus, alloc)
        try:
            if shape=='shared':
                return shared(service,loops)
            warm=16 if shape.endswith('512') else 48
            depth,exchange,final=sequence(shape,loops+warm)
            for i in range(warm):
                exchange(service,i)
            pss=service.pss()
            if alloc:
                before=snapshot(service,db/'alloc')
            start,cpu=time.monotonic_ns(),service.cpu()
            times=[]
            for i in range(warm,warm+loops):
                t=time.monotonic_ns()
                exchange(service,i)
                times.append(time.monotonic_ns()-t)
            cpu,wall=service.cpu()-cpu,time.monotonic_ns()-start
            service.query(enc(b'GET',final[0]),final[1])
            if alloc:
                after=snapshot(service,db/'alloc')
                return [(b-a)/loops for a,b in zip(before,after)]
            metrics=summarize(times,wall,cpu,depth*loops,pss)
        finally:
            service.close()
        if mode!='memory':
            reopened=Service(binary,db,mode,cpus)
            try:
                reopened.query(enc(b'GET',final[0]),final[1])
            finally:
                reopened.close()
        return metrics


def boundaries(exe):
    # The eager parser can stop after any buffered prefix without consuming a suffix.
    q = enc(b'MSET',b'a',b'1',b'b',b'2')+enc(b'GET',b'a')+enc(b'DECR',b'b')
    q += enc(b'MGET',b'b',b'a',b'b')+enc(b'INCRBY',b'a',b'5')+enc(b'GET',b'a')
    expected = b'+OK\r\n'+bulk(b'1')+b':1\r\n'+enc(b'1',b'1',b'1')+b':6\r\n'+bulk(b'6')
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        svc=Service(exe,tmp,'write-group',SERVER[:1])
        try:
            for cut in range(len(q)+1):
                svc.socket.sendall(q[:cut])
                # Receiving an incomplete last command and then its tail must yield all replies once.
                svc.socket.sendall(q[cut:])
                assert svc.reader.read(len(expected))==expected
            many=enc(b'SET',b'k',b'0')+enc(b'INCR',b'k')*75
            svc.query(many, b'+OK\r\n'+b''.join(b':%d\r\n'%k for k in range(1,76)))
            svc.socket.sendall(enc(b'INCR',b'k')+enc(b'GET',b'k')+b'bad\r\n'+enc(b'INCR',b'k'))
            assert svc.reader.readline()==b':76\r\n'
            assert svc.reader.read(len(bulk(b'76')))==bulk(b'76')
            assert svc.reader.readline().startswith(b'-ERR Protocol error:')
            assert svc.reader.read(1)==b''
        finally:
            svc.close()
        svc=Service(exe,tmp,'write-group',SERVER[:1])
        try:
            svc.query(enc(b'GET',b'k'),bulk(b'76'))
        finally:
            svc.close()


def main():
    print('server CPUs',SERVER,'client',CLIENT,flush=True)
    for exe in [BASE,HEAD]:
        print('sha256',hashlib.sha256(Path(exe).read_bytes()).hexdigest(),flush=True)
        boundaries(exe)
    shapes=[('write-group','incr16',768),('write-group','incr64',512),('write-group','mixed',768),
            ('write-published','mixed',384),('sync-group','mixed',160),
            ('sync-published','incr16',160),('write','incr16',256),('memory','shared',256),
            ('memory','del512',120),('memory','getdel512',120)]
    observed={}
    with (ROOT/'windows.csv').open('w') as f:
        w=csv.writer(f)
        w.writerow(['round','arm','mode','shape','units_per_s','service_cpu_ns_per_unit','batch_p99_us','warm_service_pss_kib'])
        for mode,shape,loops in shapes:
            pairs=[]
            for rnd in range(6):
                arms=[('A',BASE),('B',HEAD)]
                pair={}
                for arm,exe in arms if rnd%4 in (0,3) else reversed(arms):
                    row=run(exe,mode,shape,loops,SERVER[:2] if shape=='shared' else SERVER[:1])
                    w.writerow([rnd,arm,mode,shape,*row]);f.flush()
                    pair[arm]=row
                pairs.append(pair)
            observed[mode,shape]=pairs
            med=lambda i:round(statistics.median(p['B'][i]/p['A'][i] for p in pairs),3)
            print(mode,shape,'throughput cpu p99 pss ratios',*[med(i) for i in range(4)],flush=True)
    source=Path(__file__).with_name('alloc.c')
    subprocess.run(['cc','-O2','-shared','-fPIC',str(source),'-o',str(ROOT/'count.so')],check=True)
    with (ROOT/'alloc.csv').open('w') as f:
        writer=csv.writer(f)
        writer.writerow(['mode','shape','arm','malloc_per_batch','calloc_per_batch','realloc_per_batch'])
        for mode,shape in [('write-group','incr16'),('write-group','incr64'),('write-group','mixed'),('memory','incr16')]:
            for arm,exe in [('A',BASE),('B',HEAD)]:
                row=run(exe,mode,shape,128,SERVER[:1],alloc=True)
                writer.writerow([mode,shape,arm,*row])
                print('count',mode,shape,arm,*row,flush=True)

if __name__=='__main__':
    main()
