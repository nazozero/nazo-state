from pathlib import Path
import fcntl,json,os,random,struct,sys,tempfile,time,zlib
from panel import SITE,ROOT,D,LOCK,CPUS

os.sched_setaffinity(0,{CPUS[0]})
N=512
PAGE=4096

def sync_dir(path):
    d=os.open(path,os.O_RDONLY|os.O_DIRECTORY)
    os.fsync(d)
    os.close(d)

def case(p,mode,size,batch,rep):
    edge=N*size
    marker_bytes=((N*20+PAGE-1)//PAGE)*PAGE
    fd=os.open(p,os.O_RDWR|os.O_CREAT|os.O_EXCL,0o600)
    t=time.monotonic_ns()
    c=time.process_time_ns()
    data=bytes([0xa7])*65536
    for offset in range(0,edge,len(data)):
        k=min(edge-offset,len(data))
        assert os.write(fd,data[:k])==k
    if mode=='fixed':
        assert os.write(fd,bytes([0xaa])*marker_bytes)==marker_bytes
    os.fdatasync(fd);sync_dir(p.parent)
    setup_ns=time.monotonic_ns()-t
    setup_cpu=time.process_time_ns()-c
    os.lseek(fd,edge,os.SEEK_SET)
    rng=random.Random(17064)
    payloads=[rng.randbytes(size) for _ in range(N)]
    headers=[struct.pack('<QQI',size,2**64-1-size,zlib.crc32(x)) for x in payloads]
    sync=0
    cpu=time.process_time_ns()
    t=time.monotonic_ns()
    for index in range(N):
        assert os.pwrite(fd,payloads[index],index*size)==size
        assert os.write(fd,headers[index])==20
        if (index+1)%batch==0:
            b=time.monotonic_ns()
            os.fdatasync(fd)
            sync+=time.monotonic_ns()-b
    wall_ns=time.monotonic_ns()-t
    cpu_ns=time.process_time_ns()-cpu
    st=os.fstat(fd)
    assert os.pread(fd,edge,0)==b''.join(payloads)
    assert os.pread(fd,N*20,edge)==b''.join(headers)
    os.close(fd)
    return dict(site=SITE,mode=mode,bytes=size,batch=batch,rep=rep,n=N,setup_ns=setup_ns,setup_cpu_ns=setup_cpu,
                wall_ns=wall_ns,cpu_ns=cpu_ns,sync_ns=sync,syncs=N//batch,eof=st.st_size,allocated=st.st_blocks*512)
with open(LOCK,'a') as lock,open(D/'physical.jsonl','x') as out:
    for rep in range(3):
        for size,batch in ((64,1),(64,4),(4096,1),(4096,4)):
            fcntl.flock(lock,fcntl.LOCK_EX)
            with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-boundary-disk-') as d:
                x=Path(d)
                for mode in (('advancing','fixed') if (rep+SITE)%2 else ('fixed','advancing')):
                    out.write(json.dumps(case(x/mode,mode,size,batch,rep))+'\n')
                    out.flush()
            fcntl.flock(lock,fcntl.LOCK_UN)
print('PHYSICAL_DONE')
