"""TCP request/reply validation for SET predicates with optional deadline. Linux."""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import signal
import socket
import statistics
import subprocess
import tempfile
import time

def frame(*args):
    return b'*%d\r\n'%len(args) + b''.join(b'$%d\r\n'%len(x)+x+b'\r\n' for x in args)

ok, nil = b'+OK\r\n', b'$-1\r\n'
bulk = b'$1\r\na\r\n'
profiles = {
    'nx-denied': ([b'SET',b'k',b'b',b'NX'],nil),
    'xx-denied': ([b'SET',b'missing',b'b',b'XX'],nil),
    'xx-hit': ([b'SET',b'k',b'a',b'XX'],ok),
    'keep-ttl': ([b'SET',b'k',b'a',b'KEEPTTL'],ok),
    'getset': ([b'GETSET',b'k',b'a'],bulk),
    'explicit-ttl': ([b'SET',b'k',b'a',b'XX',b'PX',b'600000'],ok),
    'get': ([b'GET',b'k'],bulk),
}

def req(sock, data, expected):
    sock.sendall(data)
    seen = bytearray()
    while len(seen) < len(expected):
        chunk = sock.recv(len(expected)-len(seen))
        if not chunk: raise EOFError()
        seen.extend(chunk)
    assert seen == expected, (seen[:120],expected[:120])

def run(p,exe,arm,profile,mode,measure,count):
    with tempfile.TemporaryDirectory(dir=p.diskroot) as folder:
        dirpath = Path(folder)
        clock = dirpath/'count'
        clock.write_bytes(b'\0'*8)
        env = dict(os.environ)
        if measure == 'clock':
            env.update(LD_PRELOAD=str(p.shim), NAZO_CLOCK_FILE=str(clock))
        def nsamples(): return int.from_bytes(clock.read_bytes(),'little')
        def cpu_ticks():
            fields = Path(f'/proc/{server.pid}/stat').read_text().rsplit(')',1)[1].split()
            return int(fields[11]) + int(fields[12])
        command = ['taskset','-c',p.server_cpu,str(exe),f'127.0.0.1:{p.port}','16']
        if mode != 'memory': command += [str(dirpath/'data'),mode]
        server = subprocess.Popen(command,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE,env=env)
        try:
            for _ in range(500):
                if server.poll() is not None: raise RuntimeError(server.stderr.read().decode())
                try: sock=socket.create_connection(('127.0.0.1',p.port),timeout=10); break
                except ConnectionRefusedError: time.sleep(.006)
            else: raise TimeoutError()
            with sock:
                sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
                req(sock,frame(b'SET',b'k',b'a'),ok)
                # The timed key is permanent in conditional-only profiles.
                verb, reply=profiles[profile]
                wire=frame(*verb)*32
                expect=reply*32
                for _ in range(4): req(sock,wire,expect)
                c0,clk0=cpu_ticks(),nsamples()
                samples=[]
                start=time.monotonic_ns()
                for _ in range(count//32):
                    t=time.monotonic_ns()
                    req(sock,wire,expect)
                    samples.append(time.monotonic_ns()-t)
                ns=time.monotonic_ns()-start
                clk,cpu=nsamples()-clk0,cpu_ticks()-c0
                req(sock,frame(b'GET',b'k'),bulk)
                req(sock,frame(b'GET',b'missing'),nil)
                samples.sort()
                return dict(arm=arm,mode=mode,profile=profile,measure=measure,commands=count,
                            ns=ns,batch_p99_ns=samples[(len(samples)-1)*99//100],
                            batch_p999_ns=samples[(len(samples)-1)*999//1000],cpu_ticks=cpu,
                            ticks_per_second=os.sysconf('SC_CLK_TCK'),monotonic_calls=clk)
        finally:
            if server.poll() is None: server.kill()
            server.wait()
parser=argparse.ArgumentParser()
for n in ['a','b','out','diskroot','shim']: parser.add_argument(n,type=Path)
parser.add_argument('--server-cpu',default='0')
parser.add_argument('--port',type=int,default=22137)
p=parser.parse_args()
with p.out.open('x') as out:
    for measure,orders in [('clock',[('A','B')]),('time',list(itertools.permutations(('A','AA','B'))))]:
        for i,arms in enumerate(orders):
            for mode in ('memory','write','sync'):
                for label in profiles:
                    if mode!='memory' and measure=='time' and label not in ('nx-denied','xx-hit','explicit-ttl'):continue
                    for arm in arms:
                        exe=p.b if arm=='B' else p.a
                        n = 1024 if measure=='clock' else (131072 if mode=='memory' else (4096 if mode=='write' else 256))
                        row=run(p,exe,arm,label,mode,measure,n)
                        print(json.dumps(dict(round=i,**row)),file=out,flush=True)
