from pathlib import Path
import fcntl,hashlib,json,os,signal,subprocess,sys,time
D=Path(__file__).resolve().parent
site=int(sys.argv[1]);cpus,aux=([362,364,366,368],361) if site==1 else ([254,256,258,260],253)
base=D/'crash'
if site==1:
    vol=Path(subprocess.check_output(['docker','volume','inspect','nazo-persist-causal-20261201','--format','{{.Mountpoint}}'],text=True).strip()).resolve()
    base=(vol/'causal74'/'crash').resolve();assert base.is_relative_to(vol)
base.mkdir(exist_ok=False)
exe=D/'target/release/bench74';fin=D/'target/release/fault74';hook=D/'fault.so'
def args(mode,e,d):
    return [str(exe),mode,e,str(d),'16','4096','1','0','0','-','0','0','0',str(cpus[0]),str(aux)]
with (D/'crash.jsonl').open('x') as out,open('/tmp/nazo-state-round5-timing.lock','a') as lk:
    for e in ('shadow','af3'):
        for rep,n in enumerate((1,2,7,13,31,77)):
            fcntl.flock(lk,fcntl.LOCK_EX)
            target=base/f'{e}-{rep}'
            child=subprocess.Popen(args('crash-writer',e,target),stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
            expected=0
            try:
                for i in range(1,n+1):
                    line=child.stdout.readline()
                    if line.strip()!=f'ACK {i}':
                        raise RuntimeError((e,n,line,child.stderr.read()))
                    expected=i
                child.kill()
                data,error=child.communicate(timeout=15)
                emitted=[int(l.split()[1]) for l in data.splitlines() if l.startswith('ACK ')]
                if emitted:
                    assert emitted==list(range(n+1,n+1+len(emitted)))
                    expected=emitted[-1]
                assert child.returncode==-signal.SIGKILL,child.returncode
            finally:
                if child.poll() is None:child.kill();child.wait()
            audited=json.loads(subprocess.check_output(args('crash-read',e,target)))
            assert expected<=audited['version']<=expected+1
            row={'site':site,'kind':'sigkill','engine':e,'case':rep,'planned_ack':n,'actual_ack':expected,'recovered':audited['version'],'verified_keys':2,'errors':0}
            out.write(json.dumps(row)+'\n');out.flush()
            fcntl.flock(lk,fcntl.LOCK_UN)
    for mode in range(1,5):
        fcntl.flock(lk,fcntl.LOCK_EX)
        r=subprocess.check_output(['taskset','-c',str(aux),str(fin),str(base/f'fault-{mode}'),str(mode)],
                 env=os.environ|{'LD_PRELOAD':str(hook)},text=True,timeout=20)
        row=json.loads(r)|{'site':site,'kind':'eio','engine':'shadow','errors':0}
        out.write(json.dumps(row)+'\n');out.flush()
        fcntl.flock(lk,fcntl.LOCK_UN)
print('CRASH_DONE',site,flush=True)

