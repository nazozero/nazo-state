"""Three magnitude ranges and unmodified storage controls, through the TCP service."""
import itertools
import json
import math
import os
import socket
import subprocess
import sys
import time
from pathlib import Path

root = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(root))
from tcp import cpu_ns, frame, pss

arms = {'A': root/'A/server', 'AA': root/'A/server', 'B': root/'B/server'}
cpus = sorted(os.sched_getaffinity(0))
os.sched_setaffinity(0, {cpus[-1]})

def measure(exe, op, initial, total):
    process = subprocess.Popen(['taskset','-c',str(cpus[0]),str(exe),'127.0.0.1:0','4'],
                               stdout=subprocess.PIPE, text=True)
    try:
        port = int(process.stdout.readline().rsplit(':',1)[1])
        with socket.create_connection(('127.0.0.1',port),timeout=20) as sock, sock.makefile('rb') as buf:
            sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            key = b'counter!'
            def exchange(request, expected):
                sock.sendall(request)
                assert buf.read(len(expected)) == expected
            value = str(initial).encode()
            exchange(frame(b'SET',key,value), b'+OK\r\n')
            if op == 'incr': request = frame(b'INCR',key)*64
            elif op == 'get': request = frame(b'GET',key)*64
            else: request = frame(b'SET',key,value,b'NX')*64
            responses=[]
            for i in range(total//64):
                if op == 'incr':
                    expected=b''.join(b':'+str(initial+i*64+j+1).encode()+b'\r\n' for j in range(64))
                elif op == 'get':
                    expected=(b'$'+str(len(value)).encode()+b'\r\n'+value+b'\r\n')*64
                else: expected=b'$-1\r\n'*64
                responses.append(expected)
            times=[]
            cpu0=cpu_ns(process.pid)
            t0=time.perf_counter_ns()
            for expected in responses:
                t=time.perf_counter_ns()
                exchange(request,expected)
                times.append(time.perf_counter_ns()-t)
            wall=time.perf_counter_ns()-t0
            cpu=cpu_ns(process.pid)-cpu0
            final=str(initial+total if op=='incr' else initial).encode()
            exchange(frame(b'GET',key),b'$'+str(len(final)).encode()+b'\r\n'+final+b'\r\n')
            return dict(cpu_ns=cpu,wall_ns=wall,p99_batch_ns=sorted(times)[math.ceil(.99*len(times))-1],
                        pss_kib=pss(process.pid), operations=total)
    finally:
        process.kill()
        process.wait()
cases=[('incr',0),('incr',-10**14),('incr',10**18),('get',0),('nx',0)]
assert arms['A'].read_bytes()!=arms['B'].read_bytes()
with (root/'numeric.jsonl').open('w', buffering=1) as out:
    for i,order in enumerate(itertools.permutations(arms)):
        for j in range(len(cases)):
            op,initial=cases[(i+j)%len(cases)]
            for arm in order:
                row=measure(arms[arm],op,initial,262144)
                print(json.dumps(dict(round=i,arm=arm,op=op,initial=initial,**row)),file=out)
