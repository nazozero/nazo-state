"""Fixed-work paired driver reusing #71/#86 interfaces; no production changes."""
import argparse, fcntl, gzip, hashlib, itertools, json, os, random, shutil, socket, subprocess, sys, tempfile, time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
def sha(p):
    with Path(p).open('rb') as f: return hashlib.file_digest(f, 'sha256').hexdigest()
def output(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True)
    return {'exit':r.returncode, 'stdout':r.stdout, 'stderr':r.stderr}
def read(p):
    try: return Path(p).read_text()
    except OSError: return None
def environment():
    return {'uname':list(os.uname()), 'affinity':sorted(os.sched_getaffinity(0)),
            'cpuinfo':read('/proc/cpuinfo'), 'topology':output(['lscpu','-p=CPU,CORE,SOCKET,NODE']),
            'cgroups':read('/proc/self/cgroup'), 'mounts':read('/proc/mounts'),
            'cgroup_cpu':{n:read('/sys/fs/cgroup/cpu,cpuacct/'+n) for n in ['cpu.cfs_quota_us','cpu.cfs_period_us','cpu.stat']},
            'pmu_tool':shutil.which('perf'), 'rustc':output(['rustc','+1.100.0','-Vv']),
            'production_commit':output(['git','-C',str(ROOT),'rev-parse','HEAD']),
            'production_status':output(['git','-C',str(ROOT),'status','--porcelain']),
            'cargo_lock':sha(ROOT/'Cargo.lock'), 'harness_lock':sha(HERE/'harness/Cargo.lock')}

def native_cells():
    cells=[(w,4,8192,64,'uniform') for w in ['exists','nx_hit','ttlset','ttl','renew','persist','rmw','mget4','atomic4','batch4','mix20','mix50']]
    cells += [('read',t,k,64,'uniform') for t,k in [(1,8192),(4,8192),(1,65536),(4,65536)]]
    cells += [(w,4,65536,64,'uniform') for w in ['miss','replace','mix20','mix50']]
    cells += [(w,4,131072,64,'uniform') for w in ['insert','delete','getdel']]
    cells += [(w,4,8192,4096,'uniform') for w in ['read','replace','mix20']]
    cells += [('incr',t,8192,64,d) for t,d in [(1,'uniform'),(4,'uniform'),(4,'hot')]]
    cells += [('read',4,65536,64,d) for d in ['hot','zipf']]
    return cells

def net_cells():
    return [(w,4,8192,64,'uniform') for w in ['read','miss','replace','getdel','exists','incr','renew','mget4','atomic4','mix20','mix50']]+[
        ('read',1,8192,64,'uniform'), ('read',4,8192,4096,'uniform'),
        ('pipe_get32',4,8192,4096,'uniform'), ('read',4,8192,64,'hot')]

def launch(engine, mode, cpus, directory):
    s=socket.socket(); s.bind(('127.0.0.1',0)); port=s.getsockname()[1]; s.close()
    if engine=='nazo-wire':
        exe=ROOT/'target/release/nazo-state-server'
        cmd=[str(exe),f'127.0.0.1:{port}','128']
        if mode not in ['memory','default']: cmd += [str(directory/'db'),mode]
    else:
        exe=Path('/root/phase2-refs')/(engine+'-source')/'src'/(engine+'-server')
        cmd=[str(exe),'--bind','127.0.0.1','--port',str(port),'--dir',str(directory),'--save','',
             '--appendonly','yes' if mode!='memory' else 'no','--appendfsync','always' if mode=='sync' else 'no',
             '--auto-aof-rewrite-percentage','0','--no-appendfsync-on-rewrite','no']
        if mode=='default':cmd=[str(exe),'--bind','127.0.0.1','--port',str(port),'--dir',str(directory)]
    log=(directory/'server.log').open('wb')
    child=subprocess.Popen(['taskset','-c',str(cpus[4]),*cmd],stdout=log,stderr=subprocess.STDOUT)
    for _ in range(300):
        if child.poll() is not None: raise RuntimeError((directory/'server.log').read_text())
        try:
            with socket.create_connection(('127.0.0.1',port),timeout=.1): break
        except OSError: time.sleep(.01)
    else: child.terminate(); raise RuntimeError('server did not bind')
    return child,log,port,{'argv':cmd,'sha256':sha(exe),'server_cpu':cpus[4]}

def main():
    p=argparse.ArgumentParser(); p.add_argument('panel',choices=['native','network','typed','reliability'])
    p.add_argument('--out',type=Path,required=True);p.add_argument('--rounds',type=int,default=5)
    p.add_argument('--smoke',action='store_true')
    p.add_argument('--cells',type=Path);p.add_argument('--mode',default='memory',choices=['memory','write','sync','default'])
    p.add_argument('--total',type=int);p.add_argument('--shards',type=int,default=256)
    p.add_argument('--executable',type=Path);a=p.parse_args()
    a.out.mkdir(parents=True,exist_ok=False)
    lock=open('/tmp/nazo-phase2-93.lock','w');fcntl.flock(lock,fcntl.LOCK_EX)
    cpus=sorted(os.sched_getaffinity(0));assert len(cpus)>=6
    env=environment();(a.out/'environment.json').write_text(json.dumps(env,indent=2)+'\n')
    os.sched_setaffinity(0,{cpus[-1]})
    exe=HERE/'harness/target/release'/('phase2-native' if a.panel=='typed' else 'phase2-interface')
    if a.panel=='reliability':exe=ROOT/'target/release/examples/reliability_probe'
    if a.executable:exe=a.executable.resolve()
    if a.panel=='native':cells=native_cells();arms=['nazo','kevy']
    elif a.panel=='network':cells=net_cells();arms=['nazo-wire','redis','valkey']
    elif a.panel=='typed':
        cells=[(shape,w,4,131072 if w=='take' else 8192) for shape,w in [
            ('record','read'),('record','take'),('mixed','mixed80'),('packed','mixed80'),
            ('mixed','mixed50'),('text','read'),('bytes64','multi8'),('bytes64','write2'),('bytes64','sweep')]]
        arms=['nazo','kevy']
    else:
        cells=[(work,t,size,cycles,maint) for work,t,size,cycles,maint in [
            ('write',1,64,1,False),('write',4,64,1,False),('write',1,4096,1,False),
            ('write',4,4096,1,False),('mixed20',4,4096,1,False),('write',4,4096,4,True)]]
        arms=['memory','write','sync']
    # Formal core only; the broader interface cells are a one-pair coverage pass.
    if not a.smoke:
        if a.panel=='native':
            selected={('read',1,8192,64,'uniform'),('read',4,8192,64,'uniform'),
                ('read',4,65536,64,'uniform'),('miss',4,65536,64,'uniform'),
                ('replace',4,8192,4096,'uniform'),('getdel',4,131072,64,'uniform'),
                ('mix20',4,65536,64,'uniform'),('mix50',4,8192,64,'uniform'),
                ('incr',4,8192,64,'hot'),('renew',4,8192,64,'uniform'),
                ('atomic4',4,8192,64,'uniform'),('read',4,65536,64,'zipf')}
            cells=[c for c in cells if c in selected]
        elif a.panel=='network':
            cells=[c for c in cells if c[0] in ['read','pipe_get32','mix20','mix50','renew']]
        elif a.panel=='typed':cells=[c for c in cells if c[:2] in [('record','take'),('record','read'),('mixed','mixed80'),('packed','mixed80')]]
        else:cells=[c for c in cells if c[0]=='write' and c[1]==4 and c[2]==4096]
    if a.cells:cells=[tuple(c) for c in json.loads(a.cells.read_text())]
    orders=list(itertools.permutations(arms));jobs=[]
    for rep in range(a.rounds):
        order=list(enumerate(cells));random.Random(82001+rep).shuffle(order)
        for cid,cell in order:
            phases=['rate','tail'] if a.panel!='reliability' else ['rate','tail','alloc']
            for phase in phases:
                if a.panel=='typed' and cell[1]=='sweep' and phase=='tail':continue
                for arm in orders[(rep+cid+phases.index(phase))%len(orders)]:
                    jobs.append({'cell':cid,'parameters':cell,'repeat':rep,'phase':phase,'arm':arm})
    if a.smoke:jobs=jobs[:6]
    plan={'panel':a.panel,'jobs':jobs,'executable':str(exe),'sha256':sha(exe),'driver_sha256':sha(__file__),
          'cpus':cpus,'mode':a.mode,'requested_total':a.total,'shards':a.shards,
          'compiler':'Rust 1.100.0, edition 2024, thin LTO, one codegen unit',
          'scope':'short fixed-work processes; instrumented tails separate; no long-run or physical-exclusivity qualification'}
    (a.out/'plan.json').write_text(json.dumps(plan,indent=2)+'\n')
    with (a.out/'rounds.jsonl').open('x',buffering=1) as records, gzip.open(a.out/'raw.jsonl.gz','wt') as raw:
        for number,job in enumerate(jobs):
            child=log=None;start=time.time()
            with tempfile.TemporaryDirectory(prefix='job-',dir=a.out) as tmp:
                d=Path(tmp);arm=job['arm'];phase=job['phase'];seed=78191+job['repeat']
                if a.panel in ['native','network']:
                    work,t,keys,size,dist=job['parameters'];finite=work in ['insert','delete','getdel','nx_miss','persist']
                    total=keys if finite else (262144 if a.panel=='native' and phase=='rate' else 131072)
                    if work=='pipe_get32': total=131072 if phase=='tail' else 32768
                    if a.total:total=min(a.total,keys) if finite else a.total
                    port=pid=0
                    if a.panel=='network':
                        child,log,port,launch_receipt=launch(arm,a.mode,cpus,d)
                        job=job|{'launch':launch_receipt};pid=child.pid
                    cmd=[str(exe),arm,work,str(t),str(keys),str(size),str(total//t),'0' if phase=='rate' else '1',
                         dist,str(seed),','.join(map(str,cpus[:t])),str(a.shards),f'127.0.0.1:{port}',str(pid)]
                elif a.panel=='typed':
                    shape,work,t,keys=job['parameters'];total=keys if work=='take' else (1 if work=='sweep' else 131072)
                    if a.total:total=min(a.total,keys) if work=='take' else a.total
                    cmd=[str(exe),arm,a.mode,'throughput' if phase=='rate' else 'latency',shape,work,str(t),str(keys),
                         str(max(1,total//t)),str(a.shards),str(seed),str(d/'db'),','.join(map(str,cpus))]
                else:
                    work,t,size,cycles,maint=job['parameters'];total=4096
                    if a.total:total=a.total
                    cmd=['taskset','-c',','.join(map(str,cpus[:t])),str(exe),arm,work,{'rate':'throughput','tail':'latency','alloc':'alloc'}[phase],str(t),str(size),
                         str(total),str(seed),str(cycles),'yes' if maint else 'no',str(d/'db')]
                try:
                    run=subprocess.run(cmd,capture_output=True,text=True,timeout=300)
                    row=job|{'number':number,'command':cmd,'process_s':time.time()-start,'exit':run.returncode}
                    if run.returncode:row['error']=run.stderr[-4000:]
                    else:
                        result=json.loads(run.stdout)
                        if a.panel in ['native','network']:
                            assert result['operations']==total and result['errors']==0 and result['oracle_passed']
                        elif a.panel=='typed':assert result['verified_keys']==keys
                        row['result']=result
                    raw.write(json.dumps(row)+'\n');raw.flush()
                    if 'result' in row:
                        for name in ['api','request']:
                            if name in row['result']:row['result'][name].pop('bins',None)
                    records.write(json.dumps(row)+'\n')
                    print(number+1,len(jobs),arm,job['parameters'],phase,run.returncode,flush=True)
                    if run.returncode:raise RuntimeError(row['error'])
                finally:
                    if child:
                        child.terminate()
                        try:child.wait(timeout=5)
                        except subprocess.TimeoutExpired:child.kill();child.wait()
                        log.close()
    assert sha(exe)==plan['sha256'],'ELF changed during campaign'

if __name__=='__main__':main()
