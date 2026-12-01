import ctypes,fcntl,json,os,sqlite3,subprocess,sys,tempfile
from pathlib import Path
from run import SITE,ROOT,D,LOCK
def dbs(root):return [root/'a.db',root/'b.db']
def connect(root,mode):
    a,b=dbs(root)
    s=sqlite3.connect(a,isolation_level=None)
    s.execute('attach database ? as aux',(str(b),))
    for k in ('main','aux'):
        jm='wal' if mode=='wal' else 'delete'
        assert s.execute(f'pragma {k}.journal_mode={jm}').fetchone()==(jm,)
        s.execute(f'pragma {k}.synchronous='+('FULL' if mode=='wal' else 'EXTRA'))
    s.execute('pragma wal_autocheckpoint=0')
    return s
def init(root,mode):
    s=connect(root,mode)
    for k in ('main','aux'):
        s.execute(f'create table {k}.v (x integer not null)')
        s.execute(f'insert into {k}.v values (1)')
        s.execute(f'create table {k}.warm (x integer not null)')
        s.execute(f'insert into {k}.warm values (0)')
    s.close()
def actor(root,mode):
    s=connect(root,mode)
    if mode=='wal':
        # Materialize and synchronize both WAL headers before arming the cut.
        s.execute('begin immediate')
        for k in ('main','aux'):s.execute(f'update {k}.warm set x=1')
        s.execute('commit')
    h=ctypes.CDLL(None)
    h.arm.argtypes=(ctypes.c_int,)
    s.execute('begin immediate')
    for k in ('main','aux'):s.execute(f'update {k}.v set x=2')
    h.arm(1 if mode=='wal' else 2)
    s.execute('commit')
    print('UNEXPECTED ACK',flush=True)
if len(sys.argv)>3:actor(Path(sys.argv[3]),sys.argv[4]);sys.exit(0)

with open(LOCK,'a') as lock,open(D/'sqlite.jsonl','x') as out:
    fcntl.flock(lock,fcntl.LOCK_EX)
    for mode in ('wal','delete'):
        for rep in range(3):
            with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-sqlite-cuts-') as d:
                root=Path(d)
                init(root,mode)
                r=subprocess.run([sys.executable,__file__,str(SITE),str(ROOT),d,mode],env=os.environ|{'LD_PRELOAD':str(D/'sqlite_fault.so')},
                    capture_output=True,text=True,timeout=20)
                assert r.returncode==-9 and 'ACK' not in r.stdout,(r.stderr,r.returncode)
                names=sorted(p.name.rsplit('.',1)[-1] for p in root.iterdir())
                results=[]
                for p in dbs(root):
                    with sqlite3.connect(p) as s:
                        results.append(s.execute('select x from v').fetchone()[0])
                        assert s.execute('pragma integrity_check').fetchone()==('ok',)
                if mode=='wal':assert sorted(results)==[1,2],(mode,results,names)
                else:assert results==[1,1],(mode,results,names)
                out.write(json.dumps(dict(site=SITE,mode=mode,version=sqlite3.sqlite_version,rep=rep,results=results,names=names,
                    point='after first WAL synchronization' if mode=='wal' else 'after first database file synchronization'))+'\n')
                out.flush()
print('SQLITE_DONE')
