from pathlib import Path
from statistics import median
from threading import Barrier, Lock, Thread
import fcntl,hashlib,json,os,random,struct,subprocess,sys,time,zlib
D=Path(__file__).resolve().parent
site=int(sys.argv[1]);cores=[362,364,366,368] if site==1 else [254,256,258,260]
roots={'overlay':D/'control-io'}
if site==1:
    root=Path(subprocess.check_output(['docker','volume','inspect','nazo-persist-causal-20261201','--format','{{.Mountpoint}}'],text=True).strip()).resolve()
    path=(root/'nazo-local-durability'/'controls').resolve();assert path.is_relative_to(root)
    roots={'xfs':path}
for path in roots.values():path.mkdir(parents=True,exist_ok=True)
cases=[
 ('append',1,1,1),('init',1,1,1),('receipt',1,1,1),('receipt_init',1,1,1),
 ('init',4,1,1),('init',4,4,1),('receipt',4,1,1),('receipt',4,4,1),
 ('receipt',4,1,4),('receipt',4,4,4),('receipt_init',4,4,1)]
ITEMS=256;SIZE=4096
def sync(fd):a=time.monotonic_ns();os.fdatasync(fd);return time.monotonic_ns()-a
def pct(l,q):a=sorted(l);return a[(len(a)*q+99)//100-1]
def initfile(fd,n):
    b=b'\xa4'*262144
    for off in range(0,n,len(b)):
        n2=min(n-off,len(b))
        assert os.pwrite(fd,b[:n2],off)==n2
    os.fdatasync(fd)
def trial(root,loc,rep,case):
    mode,workers,inodes,batch=case
    p=root/f'{mode}-{workers}-{inodes}-{batch}-{rep}'
    p.mkdir()
    opened=[];locks=[];offset=[0]*inodes;receipts=[0]*inodes
    st=time.monotonic_ns()
    for i in range(inodes):
        fd=os.open(p/f'data{i}',os.O_CREAT|os.O_EXCL|os.O_RDWR,0o600)
        mark=os.open(p/f'commit{i}',os.O_CREAT|os.O_EXCL|os.O_RDWR,0o600) if 'receipt' in mode else -1
        slots=(ITEMS*workers//inodes)
        if mode!='append':initfile(fd,slots*SIZE)
        if mode=='receipt_init':initfile(mark,slots*32//batch)
        opened.append((fd,mark));locks.append(Lock())
    directory=os.open(p,os.O_DIRECTORY|os.O_RDONLY);os.fsync(directory);os.close(directory)
    init_ns=time.monotonic_ns()-st
    go=Barrier(workers+1)
    reports=[None]*workers
    def lane(t):
        try:
            os.sched_setaffinity(0,{cores[t]})
            checks=[];lat=[];sw=0;syncs=0;bytes_=0
            i=t%inodes;fd,marker=opened[i];payload=bytearray(SIZE*batch)
            go.wait()
            for j in range(0,ITEMS,batch):
                for k in range(batch):
                    payload[k*SIZE:(k+1)*SIZE]=bytes([(t*21+j+k)%251])*SIZE
                    struct.pack_into('<QQ',payload,k*SIZE,t,j+k)
                c=zlib.crc32(payload)
                start=time.monotonic_ns()
                with locks[i]:
                    off=offset[i];r=receipts[i];offset[i]+=len(payload)
                    assert os.pwrite(fd,payload,off)==len(payload)
                    sw+=sync(fd);syncs+=1;bytes_+=len(payload)
                    if marker!=-1:
                        w=struct.pack('<QQQQ',off,len(payload),c,~len(payload)&((1<<64)-1))
                        assert os.pwrite(marker,w,r)==len(w)
                        sw+=sync(marker);syncs+=1;bytes_+=len(w)
                        receipts[i]+=len(w)
                lat.append(time.monotonic_ns()-start)
                checks.append((i,off,t,j,r,c))
            reports[t]=(checks,lat,sw,syncs,bytes_)
        except BaseException as e:reports[t]=e
    threads=[Thread(target=lane,args=(i,)) for i in range(workers)]
    for t in threads:t.start()
    start=time.monotonic_ns();cpu0=time.process_time_ns();go.wait()
    for t in threads:t.join()
    elapsed=time.monotonic_ns()-start;cpu=time.process_time_ns()-cpu0
    for r in reports:
        if isinstance(r,BaseException):raise r
    latency=[x for r in reports for x in r[1]]
    n=0
    for rr in reports:
        for i,off,t,j,r,c in rr[0]:
            fd,marker=opened[i]
            actual=os.pread(fd,SIZE*batch,off)
            assert len(actual)==SIZE*batch and zlib.crc32(actual)==c
            for k in range(batch):assert struct.unpack_from('<QQ',actual,k*SIZE)==(t,j+k)
            if marker!=-1:assert struct.unpack('<QQQQ',os.pread(marker,32,r))[:3]==(off,SIZE*batch,c)
            n+=batch
    assert n==workers*ITEMS
    files=[x.stat() for x in p.iterdir()]
    for fd,marker in opened:
        os.close(fd)
        if marker!=-1:os.close(marker)
    for x in p.iterdir():x.unlink()
    p.rmdir()
    return dict(site=site,location=loc,rep=rep,mode=mode,workers=workers,inodes=inodes,batch=batch,n=n,
        wall_ns=elapsed,cpu_ns=cpu,init_ns=init_ns,bytes=sum(r[4]for r in reports),syncs=sum(r[3]for r in reports),
        sum_sync_ns=sum(r[2]for r in reports),batch_p95_ns=pct(latency,95),batch_p99_ns=pct(latency,99),
        allocated_bytes=sum(i.st_blocks*512 for i in files),verified=n)
with (D/'control.jsonl').open('x') as out,open('/tmp/nazo-state-round5-timing.lock','a') as lk:
    for loc,root in roots.items():
        for rep in range(3):
            for cell in random.Random(0x8a42+rep).sample(cases,len(cases)):
                fcntl.flock(lk,fcntl.LOCK_EX)
                row=trial(root,loc,rep,cell)
                fcntl.flock(lk,fcntl.LOCK_UN)
                out.write(json.dumps(row)+'\n');out.flush()
                print(loc,rep,*cell,round(row['n']*1e9/row['wall_ns']),flush=True)
print('CONTROL_DONE',site,flush=True)
