import os, socket, subprocess, time

from pathlib import Path

D=Path(os.environ.get('NAZO_REFERENCE_ROOT','/workspace/nazo-interface-study-20261201'))

R=['redis','valkey']

LOCK='/tmp/nazo-state-round5-timing.lock'

def geometry(site):
    return ([362,364,366,368],361) if site==1 else ([254,256,258,260],253)

def server(name,run_dir,core,mode='memory'):
    if name not in R:
        yield '-',0,0;return
    binary=D/'references'/(name+'-source')/'src'/(name+'-server')
    with socket.socket() as s:
        s.bind(('127.0.0.1',0));port=s.getsockname()[1]
    cmd=['taskset','-c',str(core),str(binary),'--bind','127.0.0.1','--port',str(port),'--protected-mode','yes','--save','',
         '--appendonly','yes' if mode!='memory' else 'no','--appendfsync',mode if mode!='memory' else 'everysec',
         '--dir',str(run_dir),'--maxmemory','0','--maxmemory-policy','noeviction','--io-threads','1','--daemonize','no',
         '--auto-aof-rewrite-percentage','0']
    start=time.monotonic_ns()
    with (run_dir/'server.log').open('wb') as f, subprocess.Popen(cmd,stdout=f,stderr=f) as p:
        try:
            deadline=time.monotonic()+12
            while True:
                if p.poll() is not None:raise RuntimeError((name,p.returncode,(run_dir/'server.log').read_text()[-1800:]))
                try:
                    with socket.create_connection(('127.0.0.1',port),.25) as s:
                        s.sendall(b'*1\r\n$4\r\nPING\r\n')
                        with s.makefile('rb') as wire:
                            if wire.readline()!=b'+PONG\r\n':raise OSError('server still loading')
                        break
                except OSError:
                    if time.monotonic()>deadline:raise
                    time.sleep(.02)
            yield f'127.0.0.1:{port}',p.pid,time.monotonic_ns()-start
        finally:
            p.terminate()
            try:p.wait(timeout=8)
            except subprocess.TimeoutExpired:p.kill();p.wait()

def throttle():
    p=Path('/sys/fs/cgroup/cpu/cpu.stat')
    return int(dict(l.split() for l in p.read_text().splitlines())['nr_throttled']) if p.exists() else 0
