"""Disposable native-only BufReader capacity ablation. Usage: panel.py CHECKOUT OUTPUT [COMMON_PROBE]."""
from pathlib import Path
import hashlib,json,os,platform,random,shutil,subprocess,sys,tempfile,time
import psutil
here=Path(__file__).resolve().parent
src,out=map(lambda p:Path(p).resolve(),sys.argv[1:3])
common=Path(sys.argv[3]) if len(sys.argv)>3 else here.parent/'probe.rs'
bound8='--bound8' in sys.argv[4:]
ceiling=8192 if bound8 else 65536
candidate='stock-bound8' if bound8 else 'stock-64'
p=src/'src/journal.rs';s=p.read_text()
old='    let mut reader = BufReader::new(&mut *file);'
assert s.count(old)==1
s=s.replace(old,'''    let mut reader = if std::env::var_os("NATIVE_REPLAY_ALTERNATE").is_some(){
        BufReader::with_capacity(length.min(65536) as usize,&mut *file)
    }else{BufReader::new(&mut *file)};'''.replace('65536',str(ceiling)))
old='    Ok((valid_end != length).then_some(valid_end))'
assert s.count(old)==1
p.write_text(s.replace(old,'''    if std::env::var_os("NATIVE_REPLAY_RSS").is_some(){
        println!("SCAN {} {} {}",length,reader.capacity(),reader.buffer().len());
        std::io::stdout().flush()?;
        std::io::stdin().read_line(&mut String::new())?;
    }
'''+old))
d=src/'examples';c=common.read_text()
# Keep the original seed, field and expiration verification, CPU, and cycle counters.
c=c.split('fn main()->io::Result<()>')[0]
for name in ('seed','key','value','verify','cpu','cycles'):
    c=c.replace('fn '+name+'(', 'pub(super) fn '+name+'(')
(d/'stock_common.rs').write_text(c)
shutil.copyfile(here/'probe.rs',d/'stock_probe.rs')
subprocess.run(['cargo','build','--release','--features','persistence','--example','stock_probe'],cwd=src,check=True)
target=Path(os.environ.get('CARGO_TARGET_DIR',src/'target')).resolve()
binary=target/'release'/'examples'/('stock_probe.exe' if os.name=='nt' else 'stock_probe')
f=out.open('w',encoding='utf8')
def save(kind,**vals):
    print(json.dumps(dict(kind=kind,**vals)),file=f,flush=True)
def gitrev(repo):
    q=subprocess.run(['git','-C',str(repo),'rev-parse','HEAD'],capture_output=True,text=True)
    return q.stdout.strip() if q.returncode==0 else None
def call(action,arm,root,n,z,shape):
    env=os.environ.copy()
    env.pop('NATIVE_REPLAY_ALTERNATE',None);env.pop('NATIVE_REPLAY_RSS',None)
    if arm==candidate:env['NATIVE_REPLAY_ALTERNATE']='1'
    cmd=[str(binary),action,str(root),str(n),str(z),shape]
    if action!='memory':
        q=subprocess.run(cmd,env=env,capture_output=True,text=True,check=True)
        return q.stdout.splitlines()
    env['NATIVE_REPLAY_RSS']='1'
    with subprocess.Popen(cmd,env=env,bufsize=1,text=True,stdin=subprocess.PIPE,stdout=subprocess.PIPE) as child:
        proc=psutil.Process(child.pid);mem=[]
        for line in child.stdout:
            words=line.split()
            if words[0] in ('BEFORE','SCAN'):
                mem.append([*words,proc.memory_info().rss])
                child.stdin.write('go\n');child.stdin.flush()
        if child.wait():raise RuntimeError('memory probe failed')
        return mem
save('env',exe=hashlib.sha256(binary.read_bytes()).hexdigest(),source=gitrev(src),os=platform.platform())
cases=[('empty',0,24,'simple'),('single',1,24,'simple'),('page',24,92,'simple'),('medium-once',1536,1024,'simple'),('short',4096,24,'twice'),('medium',1536,1024,'twice'),('large',6,262144,'twice')]
if bound8:
    cases=[('empty',0,24,'simple'),('single',1,24,'simple'),('page',24,92,'simple'),('between',128,92,'simple'),('large',6,262144,'twice')]
rounds=int(os.environ.get('NAZO_REPLAY_ROUNDS','8'))
with tempfile.TemporaryDirectory(dir=os.environ.get('RUNNER_TEMP')) as base:
    dir=Path(base)/'fixture'
    for i,(name,n,z,scope) in enumerate(cases):
        call('seed','stock-A',dir,n,z,scope)
        if scope=='twice':time.sleep(2.2)
        wal=dir/'state.wal';digest=hashlib.sha256(wal.read_bytes()).hexdigest()
        save('fixture',shape=name,rows=n,bytes=wal.stat().st_size,sha256=digest)
        for b in range(rounds):
            arms=['stock-A','stock-B',candidate];random.Random(6782+i*100+b).shuffle(arms)
            for order,arm in enumerate(arms):
                lines=call('time',arm,dir,n,z,scope)
                for line in lines:
                    _,it,wall,cpu,cycles=line.split()
                    save('time',shape=name,arm=arm,block=b,order=order,iteration=int(it),wall_ns=int(wall),cpu_ns=float(cpu),cpu_cycles=int(cycles) if os.name=='nt' else None)
                mem=call('memory',arm,dir,n,z,scope)
                assert mem[0][0]=='BEFORE' and len(mem)==(3 if scope=='twice' else 2)
                for step,(phase,length,capacity,unused,rss) in enumerate(mem[1:]):
                    assert phase=='SCAN' and int(capacity)==(min(int(length),ceiling) if arm==candidate else 8192)
                    save('mem',shape=name,arm=arm,block=b,pass_index=step,length=int(length),capacity=int(capacity),buffered=int(unused),rss=rss,initial_rss=mem[0][1])
        assert hashlib.sha256(wal.read_bytes()).hexdigest()==digest
        shutil.rmtree(dir)
