import fcntl,hashlib,itertools,json,os,subprocess,tempfile,time
from pathlib import Path
from run import ROOT,HERE,sha,environment

def main():
    out=Path('/root/phase2-native-cost');out.mkdir(exist_ok=False)
    lock=open('/tmp/nazo-phase2-93.lock','w');fcntl.flock(lock,fcntl.LOCK_EX)
    cpus=sorted(os.sched_getaffinity(0));(out/'environment.json').write_text(json.dumps(environment(),indent=2))
    os.sched_setaffinity(0,{cpus[-1]})
    exe=HERE/'harness/target/release/phase2-native-diagnostic';iface=HERE/'harness/target/release/phase2-interface'
    for mode in ['thread','process']:
        cmd=['cc','-shared','-fPIC','-O2','-o',str(out/(mode+'.so')),str(HERE/'count-alloc.c'),'-ldl']
        if mode=='process':cmd+=['-DPROCESS']
        subprocess.run(cmd,check=True)
    plan={'elf':sha(exe),'interface_elf':sha(iface),'driver':sha(__file__),'shim':sha(HERE/'count-alloc.c'),
      'cpus':cpus,'scope':'diagnostic seeding thread intervention; full take/drop remains in timed region; no production changes',
      'orders':list(itertools.permutations(['nazo-main','kevy-main','nazo-worker','kevy-worker']))}
    (out/'plan.json').write_text(json.dumps(plan,indent=2))
    with (out/'rounds.jsonl').open('x',buffering=1) as log:
        for rep in range(6):
            # balanced forward/backward orders for each engine and seeding placement
            order=['nazo-main','kevy-main','nazo-worker','kevy-worker']
            if rep%2:order.reverse()
            for arm in order:
                eng,placement=arm.split('-');env=dict(os.environ)
                if placement=='worker':env['PHASE2_WORKER_SEED']='1'
                cmd=[str(exe),eng,'memory','throughput','record','take','4','131072','32768','256',str(78191+rep),'/tmp/unused',','.join(map(str,cpus))]
                r=subprocess.run(cmd,env=env,capture_output=True,text=True,timeout=60);assert r.returncode==0,r.stderr
                log.write(json.dumps({'rep':rep,'arm':arm,'command':cmd,'result':json.loads(r.stdout)})+'\n')
        for eng in ['nazo','kevy']:
            env=dict(os.environ,LD_PRELOAD=str(out/'process.so'))
            cmd=[str(exe),eng,'memory','throughput','record','take','4','131072','32768','256','78191','/tmp/unused',','.join(map(str,cpus))]
            r=subprocess.run(cmd,env=env,capture_output=True,text=True,timeout=90);assert r.returncode==0,r.stderr
            log.write(json.dumps({'type':'allocation','arm':eng,'command':cmd,'counts':r.stderr,'result':json.loads(r.stdout)})+'\n')
        for eng,work in itertools.product(['nazo','kevy'],['read','getdel','replace']):
            n=131072;keys=131072 if work=='getdel' else 8192
            cmd=[str(iface),eng,work,'4',str(keys),'64',str(n//4),'0','uniform','78191',','.join(map(str,cpus[:4])),'256','127.0.0.1:0','0']
            env=dict(os.environ,LD_PRELOAD=str(out/'thread.so'))
            r=subprocess.run(cmd,env=env,capture_output=True,text=True,timeout=60);assert r.returncode==0,r.stderr
            log.write(json.dumps({'type':'allocation','arm':eng,'work':work,'command':cmd,'counts':r.stderr,'result':json.loads(r.stdout)})+'\n')
            trace=out/f'{eng}-{work}-syscalls.txt'
            r=subprocess.run(['strace','-f','-c','-o',str(trace),*cmd],capture_output=True,text=True,timeout=60);assert r.returncode==0,r.stderr
            log.write(json.dumps({'type':'syscalls','arm':eng,'work':work,'command':cmd,'result':json.loads(r.stdout)})+'\n')
    import ctypes
    lib=ctypes.CDLL(None,use_errno=True);attr=(ctypes.c_ubyte*128)();attr[4]=128
    fd=lib.syscall(298,ctypes.byref(attr),0,-1,-1,0)
    (out/'pmu.json').write_text(json.dumps({'machine':os.uname().machine,'event':'PERF_TYPE_HARDWARE/PERF_COUNT_HW_CPU_CYCLES','fd':fd,'errno':ctypes.get_errno()}))
    if fd>=0:os.close(fd)
    with (out/'symbols.txt').open('w') as f:subprocess.run(['nm','-C',str(iface)],stdout=f,check=True)
if __name__=='__main__':main()
