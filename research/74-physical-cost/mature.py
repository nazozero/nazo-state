from pathlib import Path
from statistics import median
import ctypes as C
import fcntl,hashlib,json,os,random,sqlite3,subprocess,sys,time
D=Path(__file__).resolve().parent
site=int(sys.argv[1]);os.sched_setaffinity(0,{362 if site==1 else 254})
base=D/'mature';base.mkdir(exist_ok=False)
if site==1:
    volume=Path(subprocess.check_output(['docker','volume','inspect','nazo-persist-causal-20261201','--format','{{.Mountpoint}}'],text=True).strip()).resolve()
    base=(volume/'causal74'/'mature').resolve()
    assert base.is_relative_to(volume)
    base.mkdir(exist_ok=False)
mount=subprocess.check_output(['findmnt','-T',str(base),'-n','-o','FSTYPE,MAJ:MIN'],text=True).split()
L=C.CDLL('liblmdb.so.0')
P=C.c_void_p
CI=C.c_int
CU=C.c_uint
class Val(C.Structure):
    _fields_=[('size',C.c_size_t),('data',P)]
def abi(name,types,ret=CI):
    f=getattr(L,name);f.argtypes=types;f.restype=ret
    return f
env_create=abi('mdb_env_create',[C.POINTER(P)])
mapsize=abi('mdb_env_set_mapsize',[P,C.c_size_t])
env_open=abi('mdb_env_open',[P,C.c_char_p,CU,CU])
env_close=abi('mdb_env_close',[P],None)
txn_begin=abi('mdb_txn_begin',[P,P,CU,C.POINTER(P)])
txn_commit=abi('mdb_txn_commit',[P])
txn_abort=abi('mdb_txn_abort',[P],None)
db_open=abi('mdb_dbi_open',[P,C.c_char_p,CU,C.POINTER(CU)])
put=abi('mdb_put',[P,CU,C.POINTER(Val),C.POINTER(Val),CU])
get=abi('mdb_get',[P,CU,C.POINTER(Val),C.POINTER(Val)])
delete=abi('mdb_del',[P,CU,C.POINTER(Val),C.POINTER(Val)])
version=abi('mdb_version',[C.POINTER(CI)]*3,C.c_char_p)
error=abi('mdb_strerror',[CI],C.c_char_p)
copy=abi('mdb_env_copy2',[P,C.c_char_p,CU])
def ck(i):
    if i:raise OSError(i,error(i).decode())
def val(b):
    a=C.c_char_p(b)
    return Val(len(b),C.cast(a,P)),a
class Lmdb:
    def __init__(self,p):
        self.env=P();ck(env_create(C.byref(self.env)));ck(mapsize(self.env,128*1024**2))
        ck(env_open(self.env,os.fsencode(p),0,0o600))
        t=self.begin(False);self.db=CU();ck(db_open(t,None,0,C.byref(self.db)));ck(txn_commit(t))
    def begin(self,read):
        t=P();ck(txn_begin(self.env,None,0x20000 if read else 0,C.byref(t)));return t
    def write(self,k,v):
        t=self.begin(False)
        try:
            kb,hold=val(k);vb,hold2=val(v)
            ck(put(t,self.db,C.byref(kb),C.byref(vb),0))
        except BaseException:
            txn_abort(t);raise
        ck(txn_commit(t))
    def remove(self,k):
        t=self.begin(False)
        try:
            kb,hold=val(k);ck(delete(t,self.db,C.byref(kb),None))
        except BaseException:
            txn_abort(t);raise
        ck(txn_commit(t))
    def read(self,k):
        t=self.begin(True)
        try:
            kb,hold=val(k);out=Val();i=get(t,self.db,C.byref(kb),C.byref(out))
            if i==-30798:return None
            ck(i);return C.string_at(out.data,out.size)
        finally:txn_abort(t)
    def checkpoint(self,path):
        path.mkdir()
        ck(copy(self.env,os.fsencode(path),1))
    def close(self):env_close(self.env)
class Sqlite:
    def __init__(self,p):
        self.c=sqlite3.connect(p/'data.sqlite',isolation_level=None)
        assert self.c.execute('PRAGMA journal_mode=WAL').fetchone()[0]=='wal'
        self.c.execute('PRAGMA synchronous=FULL')
        assert self.c.execute('PRAGMA synchronous').fetchone()==(2,)
        self.c.execute('PRAGMA wal_autocheckpoint=0')
        self.c.execute('CREATE TABLE IF NOT EXISTS kv(k BLOB PRIMARY KEY, v BLOB NOT NULL) WITHOUT ROWID')
    def write(self,k,v):self.c.execute('INSERT INTO kv VALUES(?,?) ON CONFLICT(k) DO UPDATE SET v=excluded.v',(k,v))
    def remove(self,k):assert self.c.execute('DELETE FROM kv WHERE k=?',(k,)).rowcount==1
    def read(self,k):
        r=self.c.execute('SELECT v FROM kv WHERE k=?',(k,)).fetchone()
        return r[0] if r else None
    def checkpoint(self,path):assert self.c.execute('PRAGMA wal_checkpoint(TRUNCATE)').fetchone()[0]==0
    def close(self):self.c.close()

def bytes_(p):
    f=[v.stat() for v in p.iterdir() if v.is_file()]
    return sum(x.st_size for x in f),sum(x.st_blocks*512 for x in f)
def timeit(f):
    start=time.monotonic_ns();cpu=time.process_time_ns();v=f()
    return (time.monotonic_ns()-start,time.process_time_ns()-cpu,v)
def value(k,v):
    return k.to_bytes(8,'little')+v.to_bytes(8,'little')+bytes([(k+29*v)%256])*4080
def stats(samples):
    x=sorted(samples);return [x[(len(x)*p+99)//100-1] for p in (50,95,99)]
classes={'lmdb':Lmdb,'sqlite_wal_full':Sqlite}
keys=128;n=2048
with (D/'mature.jsonl').open('x') as out,open('/tmp/nazo-state-round5-timing.lock','a')as lock:
    for rep in range(3):
        for name in (classes if rep%2==0 else reversed(classes)):
            fcntl.flock(lock,fcntl.LOCK_EX)
            cls=classes[name];d=base/f'{name}-{rep}';d.mkdir()
            o0,c0,db=timeit(lambda:cls(d))
            effective=[0]*keys
            def fill():
                for ver in range(4):
                    for k in range(keys):
                        db.write(k.to_bytes(8,'little'),value(k,ver&1));effective[k]=ver&1
            init_c=timeit(fill)[:2]
            rand=random.Random(0x7400+rep);samples=[]
            start=time.monotonic_ns();cpu=time.process_time_ns()
            for _ in range(n):
                k=rand.randrange(keys);effective[k]^=1
                now=time.monotonic_ns();db.write(k.to_bytes(8,'little'),value(k,effective[k]))
                samples.append(time.monotonic_ns()-now)
            wall=time.monotonic_ns()-start;cpu=time.process_time_ns()-cpu
            grown=bytes_(d)
            def audit(db):
                for k,v in enumerate(effective):assert db.read(k.to_bytes(8,'little'))==value(k,v)
            audit(db)
            cp=timeit(lambda:db.checkpoint(base/(d.name+'-compact')))[:2]
            after_checkpoint=bytes_(d)
            if name=='lmdb':
                snap=base/(d.name+'-compact')
                copy_size=bytes_(snap);copied=cls(snap);audit(copied);copied.close()
            else:copy_size=None
            db.close()
            open2=timeit(lambda:cls(d));db=open2[2];audit(db)
            def clear():
                for k in range(keys):db.remove(k.to_bytes(8,'little'))
            rm=timeit(clear)[:2];db.close()
            db=cls(d)
            for k in range(keys):assert db.read(k.to_bytes(8,'little')) is None
            db.close()
            r=dict(site=site,engine=name,rep=rep,mount=mount,n=n,keys=keys,value_bytes=4096,workers=1,version=(version(None,None,None).decode() if name=='lmdb' else sqlite3.sqlite_version),
                   wall_ns=wall,cpu_ns=cpu,p50_p95_p99_ns=stats(samples),open_wall_cpu=[o0,c0],init_wall_cpu=init_c,
                   grow_size=grown,maintenance_wall_cpu=cp,after_maintenance_size=after_checkpoint,compact_copy_size=copy_size,
                   reopen_wall_cpu=open2[:2],delete_wall_cpu=rm,verified=keys,final_empty=True,errors=0)
            out.write(json.dumps(r,separators=(',',':'))+'\n');out.flush()
            print('MATURE',site,name,rep,round(n*1e9/wall),flush=True)
            fcntl.flock(lock,fcntl.LOCK_UN)
print('MATURE_DONE',site,flush=True)

