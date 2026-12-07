"""Run from any checkout on Linux, with at least 8 permitted CPU IDs numbered 0–7.
Usage: python run.py /path/to/main/server /path/to/candidate/server /ext4/scratch
The four-caller SET client and historical scheduled-arrival GET client are built locally.
JSON lines go to stdout. All opens use fresh directories and fresh server processes.
"""
import fcntl, hashlib, json, os, subprocess, sys, tarfile, tempfile
from pathlib import Path
from contextlib import contextmanager

here=Path(__file__).resolve().parent
args=list(map(Path,sys.argv[1:4]))
scratch=args[2].resolve()
scratch.mkdir(parents=True,exist_ok=True)
def sha(path): return hashlib.sha256(path.read_bytes()).hexdigest()

@contextmanager
def service(binary,cpus,mode):
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        args=['taskset','-c',cpus,str(binary),'127.0.0.1:0','4']
        if mode!='memory': args += [str(Path(root)/'state'),mode]
        p=subprocess.Popen(args,stdout=subprocess.PIPE,text=True)
        try:
            port=p.stdout.readline().strip().split(':')[-1]
            assert port.isnumeric()
            yield p,port
        finally:
            p.terminate(); p.wait(timeout=10)

def cpu_ns(pid):
    return sum(int((task/'schedstat').read_text().split()[0]) for task in Path(f'/proc/{pid}/task').iterdir())
with tempfile.TemporaryDirectory(dir=scratch) as temp:
    work=Path(temp)
    queue=here.parents[1]/'full-path-44325'/'queue-evidence.tar.gz'
    with tarfile.open(queue) as archive: (work/'queue.cc').write_bytes(archive.extractfile('client.cc').read())
    subprocess.run(['c++','-std=c++17','-O2','-pthread',work/'queue.cc','-o',work/'queue'],check=True)
    subprocess.run(['c++','-std=c++20','-O2','-pthread',here/'puts.cc','-o',work/'puts'],check=True)
    cases=[(m,key,pattern) for m in ('memory','write','sync') for key,pattern in [('shared','changing'),('shared','same'),('independent','changing')]]
    cases.extend([('memory', 'queue',p) for p in ('p1','mixed','loaded')])
    selected=os.environ.get('TCP_CASES')
    if selected:
        requested={tuple(case.split(':')) for case in selected.split(',')}
        assert requested <= set(cases)
        cases=[case for case in cases if case in requested]
    for rnd in range(int(os.environ.get('ROUNDS','6'))):
        for mode,key,pattern in cases:
            for idx in ([0,1] if rnd%2==0 else [1,0]):
                binary=args[idx].resolve()
                with open('/tmp/nazo-unified-9218-bench.lock','a') as lock:
                    fcntl.flock(lock,fcntl.LOCK_EX)
                    with service(binary,'0' if key=='queue' else '0-3',mode) as (server,port):
                        before=cpu_ns(server.pid)
                        if key=='queue':
                            step,large={'p1':(0,0),'mixed':(25000,600000),'loaded':(25000,300000)}[pattern]
                            cmd=[work/'queue',port,'12000',str(step),str(large)]
                        else: cmd=[work/'puts',port,os.environ.get('TCP_PUTS_PER_CALLER','256'),key,pattern]
                        data=json.loads(subprocess.check_output(cmd,timeout=90))
                        data['cpu_ns_including_warmup']=cpu_ns(server.pid)-before
                        mem=Path(f'/proc/{server.pid}/smaps_rollup').read_text().splitlines()
                        data['pss_kib']=int(next(l for l in mem if l.startswith('Pss:')).split()[1])
                        print(json.dumps(dict(round=rnd,mode=mode,key=key,pattern=pattern,variant=['main','candidate'][idx],binary_sha256=sha(binary),**data)),flush=True)
