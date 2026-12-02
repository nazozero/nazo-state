"""Time only #86 four-caller 4-KiB overwrite, with the exact upstream argv generator."""
from pathlib import Path
from types import SimpleNamespace
import argparse,fcntl,gzip,hashlib,importlib.util,json,os,platform,subprocess,time

def sha(path):
    with path.open('rb') as f: return hashlib.file_digest(f,'sha256').hexdigest()
def optional(path):
    try: return Path(path).read_text().strip()
    except OSError: return None

if __name__=='__main__':
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--cpus',default='0,2,4,6,8')
    ap.add_argument('--lock',default='/tmp/f21401-public-timing.lock')
    args=ap.parse_args()
    evidence=Path(__file__).resolve().parent; run=evidence.parent
    source=run/'tools/native_panel.py'
    spec=importlib.util.spec_from_file_location('native_panel',source)
    native=importlib.util.module_from_spec(spec); spec.loader.exec_module(native)
    bin_dir=run/'bin'; bin_dir.mkdir(exist_ok=True)
    hashes={}
    for arm in ('base','candidate'):
        target=run/'build'/arm/'release/acceptance-closed'
        link=bin_dir/(arm+'-accept')
        if not link.exists(): link.symlink_to(target)
        assert link.resolve()==target.resolve()
        hashes[arm]=sha(link)
    assert set(map(int,args.cpus.split(',')))<=os.sched_getaffinity(0)
    out=evidence/'raw'; out.mkdir(exist_ok=True)
    cli=SimpleNamespace(bin=bin_dir,base='base',mask=args.cpus)
    order=[['base','candidate'] if i%2==0 else ['candidate','base'] for i in range(6)]
    jobs=[native.closed(cli,('changing_write',4,4096,65536),arm,r,ob)
          for r,arms in enumerate(order) for ob in ('throughput','latency') for arm in arms]
    p={'schema':'F-21401-sweep-only-onecell-v1','source':{'base':'726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63','candidate':'75dc6a2240a608556b527d9fc4fec6ce69036890','observer':'1756e09dbb55aa1af71165dbf1ad9f0662a22722'},'elf_sha256':hashes,'input_identity_sha256':sha(evidence/'input-identity.json'),'driver_sha256':sha(Path(__file__)),'upstream_argv_generator_sha256':sha(source),'architecture':platform.machine(),'kernel':platform.release(),'cpu_model':[l.split(':',1)[1].strip() for l in Path('/proc/cpuinfo').read_text().splitlines() if l.startswith('model name')][0],'affinity':sorted(os.sched_getaffinity(0)),'mask':args.cpus,'cpu_max':optional('/sys/fs/cgroup/cpu.max'),'physical_exclusivity':'unverified','lock':args.lock,'lock_scope':'whole two-arm observer pair','schedule':order,'jobs':jobs,'review_bounds':{'throughput_min':0.95,'cpu_rss_pss_max':1.05,'p95_p99_p999_max':1.10},'observed_wall':'max(worker elapsed, maintenance), must exceed 0.001 s','p999_minimum_per_process':100000}
    plan=evidence/'plan.json'
    with plan.open('x') as f: f.write(json.dumps(p,indent=2)+'\n')
    plan_sha=sha(plan)
    with open(args.lock,'a') as lock,(evidence/'rounds.jsonl').open('x') as log:
        for i in range(0,len(jobs),2):
            fcntl.flock(lock,fcntl.LOCK_EX)
            try:
                for j in jobs[i:i+2]:
                    arm,rep,ob=j['arm'],j['repeat'],j['observer']
                    assert sha(Path(j['cmd'][3]))==hashes[arm]
                    start=time.time_ns(); cp=subprocess.run(j['cmd'],capture_output=True); end=time.time_ns()
                    label=f'{rep+1}-{ob}-{arm}'
                    raw=out/(label+'.json.gz'); raw.write_bytes(gzip.compress(cp.stdout,compresslevel=1,mtime=0))
                    (out/(label+'.stderr')).write_bytes(cp.stderr)
                    if cp.returncode: raise RuntimeError((label,cp.returncode,cp.stderr.decode()[:200]))
                    root=json.loads(cp.stdout)['result']; m=root['measurement']; w=m['workers']; n=j['n']
                    assert m['operations']==m['write_operations']==n and m['errors']==m['read_operations']==m['maintenance_calls']==0
                    assert m['maintenance_completion_seconds']==0 and root['warmup']['operations']==32768
                    assert len(w)==4 and all(t['operations']==n//4 for t in w)
                    assert root['oracle']['passed'] and root['oracle']['verified_keys']==65536
                    wall=max([m['maintenance_completion_seconds']]+[v['elapsed_seconds'] for v in w])
                    assert wall==m['elapsed_seconds'] and wall>.001
                    assert m['latency']['samples']==m['write_latency']['samples']==(n if ob=='latency' else 0)
                    assert m['read_latency']['samples']==0 and (ob!='latency' or m['latency']['samples']>=100000)
                    assert ob!='latency' or all(t['latency']['samples']==n//4 for t in w)
                    row={k:v for k,v in j.items() if k!='cmd'}
                    row.update({k:m[k] for k in ('operations_per_second','total_cpu_ns_per_operation','client_sampled_peak','latency','read_latency','write_latency','maintenance_calls','maintenance_completion_seconds','read_operations','write_operations','elapsed_seconds','process_cpu_before_ns','process_cpu_after_ns','process_cpu_wall_window_ns')})
                    row.update(oracle=root['oracle'],original_stdout_sha256=hashlib.sha256(cp.stdout).hexdigest(),raw_sha256=sha(raw),plan_sha256=plan_sha,raw=raw.name,started_unix_ns=start,finished_unix_ns=end,elf_sha256=hashes[arm])
                    print(json.dumps(row,separators=(',',':')),file=log,flush=True)
                    print(label,round(wall,3),flush=True)
            finally: fcntl.flock(lock,fcntl.LOCK_UN)
