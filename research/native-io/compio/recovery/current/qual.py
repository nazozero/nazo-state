"""Real #152 checkpoint recovery and source/borrow shape comparisons inside the patched WAL service checkout."""
from pathlib import Path
import hashlib,json,os,random,shutil,subprocess,sys,tempfile,time
here=Path(__file__).resolve().parent
tree,target,out=(Path(p).resolve() for p in sys.argv[1:4])
p=(here.parent/'probe.rs').read_text()
old='        "seed"=>seed(p,n,sz)?,'
assert p.count(old)==1
p=p.replace(old,old+'''
        "edge-seed"=>{
            let db=Db::open_with_shards(p,4)?;
            db.put(b"edge",&value(23,sz),None)?;
            db.durability_barrier()?;
        }
        "edge-read"=>{
            let db=Db::open_with_shards(p,4)?;
            db.read(b"edge",|r|assert_eq!(r,Some(value(23,sz).as_slice())))?;
            assert_eq!(db.ttl(b"edge")?,Some(None));
        }''')
(tree/'examples'/'replay_current.rs').write_text(p)
subprocess.run(['cargo','build','--release','--target-dir',str(target),'--features','persistence','--example','replay_current'],cwd=tree,check=True)
binary=target/'release'/'examples'/('replay_current.exe' if os.name=='nt' else 'replay_current')
f=out.open('w',encoding='utf8')
def save(kind,**values):print(json.dumps(dict(kind=kind,**values)),file=f,flush=True)
save('build',exe=hashlib.sha256(binary.read_bytes()).hexdigest())
def run(action,db,n,z,mode,trace=False,bound=False):
    env={**os.environ,'NAZO_REPLAY_IO':mode,'NAZO_FILE_IO':mode if mode in ('full','driver') else 'native'}
    if trace:env['NAZO_REPLAY_TRACE']='1'
    else:env.pop('NAZO_REPLAY_TRACE',None)
    if bound:env['NAZO_DIAGNOSTIC_BOUND8']='1'
    else:env.pop('NAZO_DIAGNOSTIC_BOUND8',None)
    q=subprocess.run([str(binary),action,str(db),str(n),str(z)],env=env,text=True,capture_output=True)
    if q.returncode:raise RuntimeError((q.args,mode,q.stdout,q.stderr))
    scans=[ln.split() for ln in q.stderr.splitlines() if ln.startswith('SCAN ')]
    return q.stdout.splitlines(),scans
def counts(traces):return [tuple(map(int,s[2:])) for s in traces]
with tempfile.TemporaryDirectory(dir=os.environ.get('RUNNER_TEMP')) as tmp:
    tmp=Path(tmp)
    for z in (512,16384,49152):
        db=tmp/'edge'
        run('edge-seed',db,1,z,'stock')
        for bound in (False,True):
            expected=None
            for layer in ('stock','matched','full','driver'):
                _,s=run('edge-read',db,1,z,layer,True,bound)
                actual=counts(s)
                if expected is None:expected=actual
                assert actual==expected and len(s)==1,(layer,z,bound,actual,expected)
                fills,total,hits,borrowed,misses,fallback=actual[0]
                assert hits==int(z<8192 if bound else z<32768) and misses==1-hits
                save('edge',value=z,limit=8192 if bound else 32768,layer=layer,trace=s)
        shutil.rmtree(db)
    for n,z in ((1536,1024),(6,262144)):
        db=tmp/'seed';run('seed',db,n,z,'stock');time.sleep(2.2)
        digest=hashlib.sha256((db/'state.wal').read_bytes()).hexdigest()
        expected=None
        for layer in ('stock','matched','full','driver'):
            check=tmp/'copy';shutil.copytree(db,check)
            result,s=run('contract',check,n,z,layer,True)
            assert result[0].startswith('PASS')
            save('contract',value=z,layer=layer,result=result,scans=s)
            shutil.rmtree(check)
            _,s=run('time',db,n,z,layer,True)
            actual=counts(s)
            if expected is None:expected=actual
            assert len(s)==2 and actual==expected,(layer,s,expected)
            save('replay',value=z,layer=layer,scans=s)
        for block in range(6):
            order=['stock','matched','full','driver']
            random.Random(1520+n+block).shuffle(order)
            for layer in order:
                lines,_=run('time',db,n,z,layer)
                for line in lines:
                    _,i,wall,cpu,cycles=line.split()
                    save('open',value=z,layer=layer,block=block,iteration=int(i),wall_ns=int(wall),cpu_ns=float(cpu),cpu_cycles=int(cycles) if os.name=='nt' else None)
        assert hashlib.sha256((db/'state.wal').read_bytes()).hexdigest()==digest
        shutil.rmtree(db)
