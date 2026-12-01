from pathlib import Path
import fcntl,json,os,random,sqlite3,subprocess,sys,tempfile,time
D=Path(__file__).resolve().parent
site=int(sys.argv[1]);root=Path(sys.argv[2]).resolve()
N=256; W=4096
KEYS=32
PIN=362 if site==1 else 254
os.sched_setaffinity(0,{PIN})
def fstat(path):
    return dict(logical_bytes=path.stat().st_size,allocated_bytes=path.stat().st_blocks*512)
def syncdir(path):
    fd=os.open(path,os.O_RDONLY|os.O_DIRECTORY)
    try:os.fsync(fd)
    finally:os.close(fd)
def initwrite(mode,root):
    name=root/'data'
    fd=os.open(name,os.O_CREAT|os.O_EXCL|os.O_RDWR,0o600)
    wall=time.monotonic_ns();cpu=time.process_time_ns()
    if mode=='fallocate':os.posix_fallocate(fd,0,N*W)
    elif mode=='sparse':os.ftruncate(fd,N*W)
    elif mode=='initialized':
        for i in range(0,N,16):assert os.pwrite(fd,b'Z'*(16*W),i*W)==16*W
    os.fdatasync(fd);syncdir(root)
    init_ns=time.monotonic_ns()-wall;init_cpu_ns=time.process_time_ns()-cpu
    init_bytes=fstat(name)
    v=[bytes([i%251])*W for i in range(N)]
    wall=time.monotonic_ns();cpu=time.process_time_ns()
    for i,b in enumerate(v):
        assert os.pwrite(fd,b,i*W)==W
        os.fdatasync(fd)
    wall_ns=time.monotonic_ns()-wall;cpu_ns=time.process_time_ns()-cpu
    os.close(fd)
    with name.open('rb') as f:
        for b in v:assert f.read(W)==b
    return dict(init_ns=init_ns,init_cpu_ns=init_cpu_ns,init_size=init_bytes,final_size=fstat(name),
        init_app_bytes=N*W if mode=='initialized' else 0,syncs=N,verified=N,wall_ns=wall_ns,cpu_ns=cpu_ns)
def connect(path,mode):
    s=sqlite3.connect(path,isolation_level=None)
    assert s.execute(f'pragma journal_mode={mode}').fetchone()[0]==mode
    s.execute('pragma synchronous=FULL')
    assert s.execute('pragma synchronous').fetchone()[0]==2
    s.execute('pragma wal_autocheckpoint=0')
    return s
def sql(mode,root):
    db=root/'state.db'
    wall=time.monotonic_ns();cpu=time.process_time_ns()
    s=connect(db,mode)
    s.execute('create table state(k integer primary key, v blob not null)')
    initial=b'0'*W
    s.execute('begin')
    s.executemany('insert into state values (?,?)',((i,initial)for i in range(KEYS)))
    s.execute('commit')
    init_ns=time.monotonic_ns()-wall;init_cpu_ns=time.process_time_ns()-cpu
    expected=[initial]*KEYS
    events=[(bytes([i%251])*W,i%KEYS) for i in range(N)]
    wall=time.monotonic_ns();cpu=time.process_time_ns()
    for v,k in events:
        s.execute('begin immediate')
        s.execute('update state set v=? where k=?',(v,k))
        s.execute('commit')
        expected[k]=v
    wall_ns=time.monotonic_ns()-wall;cpu_ns=time.process_time_ns()-cpu
    live={p.suffix:fstat(p) for p in root.iterdir()}
    t=time.monotonic_ns()
    if mode=='wal': assert s.execute("pragma wal_checkpoint(TRUNCATE)").fetchone()==(0,0,0)
    s.close()
    maintenance_close_ns=time.monotonic_ns()-t
    t=time.monotonic_ns()
    a=sqlite3.connect(db)
    assert [v for (v,) in a.execute('select v from state order by k')]==expected
    assert a.execute('pragma integrity_check').fetchone()==('ok',)
    a.close()
    return dict(sqlite=sqlite3.sqlite_version,wall_ns=wall_ns,cpu_ns=cpu_ns,init_ns=init_ns,init_cpu_ns=init_cpu_ns,
                before_maintenance=live,maintenance_close_ns=maintenance_close_ns,reopen_audit_ns=time.monotonic_ns()-t,verified=N)
with open('/tmp/nazo-state-round5-timing.lock','a') as lk,open(D/'extra.jsonl','x') as out:
    for rep in range(3):
        for mode in random.Random(20261201+rep).sample(['append','sparse','fallocate','initialized','persist','truncate','wal'],7):
            fcntl.flock(lk,fcntl.LOCK_EX)
            with tempfile.TemporaryDirectory(dir=root,prefix='nazo74-extra-') as dir:
                z=(initwrite if mode in ('append','sparse','fallocate','initialized') else sql)(mode,Path(dir))
            fcntl.flock(lk,fcntl.LOCK_UN)
            out.write(json.dumps(z|dict(site=site,mode=mode,rep=rep,n=N))+'\n')
            out.flush()
print('EXTRA_DONE',site)
