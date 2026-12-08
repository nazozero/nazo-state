"""Study-only single-binary ordinary WAL reopen using native, full, or direct positioned reads."""
import hashlib,json,os,platform,random,shutil,subprocess,sys,tempfile,time
from pathlib import Path
HERE=Path(__file__).resolve().parent
root,up,out=(Path(a).resolve() for a in sys.argv[1:4])
subprocess.run([sys.executable,str(HERE/'apply.py'),str(root),str(up)],check=True)
shutil.copyfile(HERE/'probe.rs',root/'examples'/'replay_panel.rs')
subprocess.run(['cargo','build','--release','--features','persistence','--example','replay_panel'],cwd=root,check=True)
target=Path(os.environ.get('CARGO_TARGET_DIR',root/'target')).resolve()
bin=target/'release'/'examples'/('replay_panel.exe' if os.name=='nt' else 'replay_panel')
elf=hashlib.sha256(bin.read_bytes()).hexdigest()
rows=out.open('w',encoding='utf8')
def record(kind,**info):
    print(json.dumps(dict(kind=kind,**info)),file=rows,flush=True)
def invoke(action,fixture,n,z,arm='stock',cap=8192,trace=False):
    env={**os.environ,'NAZO_REPLAY_IO':arm.split('-')[0],'NAZO_REPLAY_BUFFER':str(cap)}
    if trace:env['NAZO_REPLAY_TRACE']='1'
    q=subprocess.run([str(bin),action,str(fixture),str(n),str(z)],env=env,text=True,capture_output=True)
    if q.returncode:raise RuntimeError((q.args,arm,cap,q.stdout,q.stderr))
    return q.stdout.strip(),[s.split() for s in q.stderr.splitlines() if s.startswith('SCAN ')]
def rev(tree):
    r=subprocess.run(['git','-C',str(tree),'rev-parse','HEAD'],capture_output=True,text=True)
    return r.stdout.strip() if r.returncode==0 else None
record('env',exe=elf,os=platform.platform(),nazo=rev(root),compio=rev(up))
bounds=[('short',4096,24),('medium',1536,1024),('large',6,262144)]
rounds=int(os.environ.get('NAZO_REPLAY_ROUNDS','7'))
with tempfile.TemporaryDirectory(dir=os.environ.get('RUNNER_TEMP')) as d:
    d=Path(d)
    for idx,(name,n,z) in enumerate(bounds):
        seed=d/'original'
        invoke('seed',seed,n,z)
        time.sleep(2.2)
        data=seed/'state.wal'
        digest=hashlib.sha256(data.read_bytes()).hexdigest()
        record('fixture',shape=name,rows=n,value=z,bytes=data.stat().st_size,sha256=digest)
        modes=[('stock-A',8192),('stock-B',8192)]+[(a,k) for a in ('matched','full','driver') for k in (8192,65536)]
        traces={}
        for arm,cap in modes:
            if arm=='stock-B': continue
            chk=d/'contract'
            shutil.copytree(seed,chk)
            result,steps=invoke('contract',chk,n,z,arm,cap,True)
            assert result.startswith('PASS ')
            record('contract',shape=name,arm=arm,buffer=cap,result=result,passes=steps)
            if arm!='stock-A':
                _,scans=invoke('time',seed,n,z,arm,cap,True)
                assert len(scans)==2,(arm,scans)
                counts=[s[2:] for s in scans]
                if cap in traces:assert counts==traces[cap],(arm,counts,traces[cap])
                else:traces[cap]=counts
                record('trace',shape=name,arm=arm,buffer=cap,passes=scans)
            shutil.rmtree(chk)
        for b in range(rounds):
            ordered=modes.copy()
            random.Random(89173+idx*100+b).shuffle(ordered)
            for position,(arm,cap) in enumerate(ordered):
                result,_=invoke('time',seed,n,z,arm,cap)
                for measurement in result.splitlines():
                    _,iteration,wall,cpu,cycles=measurement.split()
                    record('open',shape=name,block=b,position=position,arm=arm,buffer=cap,iteration=int(iteration),wall_ns=int(wall),cpu_ns=float(cpu),cpu_cycles=int(cycles) if os.name=='nt' else None)
        assert hashlib.sha256(data.read_bytes()).hexdigest()==digest
        shutil.rmtree(seed)
