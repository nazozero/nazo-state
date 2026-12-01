from pathlib import Path
from statistics import median
import ctypes,errno,fcntl,hashlib,json,mmap,os,random,struct,subprocess,sys,time
D=Path(__file__).resolve().parent
site=int(sys.argv[1]);cpu=362 if site==1 else 254
os.sched_setaffinity(0,{cpu})
lock='/tmp/nazo-state-round5-timing.lock'
root=D/'io';root.mkdir(exist_ok=True)
locations={'overlay':root}
if site==1:
    volume=subprocess.check_output(['docker','volume','inspect','nazo-persist-causal-20261201','--format','{{.Mountpoint}}'],text=True).strip()
    base=Path(volume).resolve()
    xfs=(base/'causal74').resolve()
    assert xfs.is_relative_to(base)
    xfs.mkdir(exist_ok=True)
    locations['xfs']=xfs
libc=ctypes.CDLL(None,use_errno=True)
def support_setup():
    p=ctypes.create_string_buffer(120);r=libc.syscall(425,2,ctypes.byref(p))
    if r>=0:os.close(r);return 'setup accepted'
    return errno.errorcode.get(ctypes.get_errno())
def event():
    p=ctypes.create_string_buffer(128);struct.pack_into('=IIQ',p,0,0,128,0);struct.pack_into('=Q',p,40,96)
    fd=libc.syscall(298,ctypes.byref(p),0,-1,-1,8)
    if fd>=0:os.close(fd);return 'available'
    return errno.errorcode.get(ctypes.get_errno())
def fs(p):return subprocess.check_output(['findmnt','-T',str(p),'-n','-o','FSTYPE,MAJ:MIN'],text=True).split()
identity={'site':site,'cpu':cpu,'kernel':os.uname().release,'io_uring_setup':support_setup(),'perf_cycles':event(),
          'mounts':{k:fs(p) for k,p in locations.items()},'proc_atomic_write_limit_file':Path('/sys/block/md0/queue/atomic_write_unit_min_bytes').exists()}
def timing(vals):
    t=sorted(vals)
    return [t[min(len(t)-1,(len(t)*p+99)//100-1)] for p in (50,95,99)]
N=384
modes=('append','overwrite','shadow','ordered','mmap','direct','fdatasync_clean')
def trial(location,root,mode,rep,size):
    path=root/f'control-{site}-{mode}-{rep}-{size}'
    modeflags=os.O_DIRECT|os.O_DSYNC if mode=='direct' else 0
    data_size=max(size,4096) if mode=='direct' else size
    fd=os.open(path,os.O_RDWR|os.O_CREAT|os.O_EXCL|modeflags,0o600)
    data=mmap.mmap(-1,data_size)
    data[:]=bytes([0x5a])*data_size
    meta=bytearray(4096)
    mapping=None
    starts=time.monotonic_ns()
    try:
        if mode not in ('append','fdatasync_clean'):
            os.posix_fallocate(fd,0,32768)
            os.fdatasync(fd)
        if mode=='mmap':mapping=mmap.mmap(fd,32768)
        setup=time.monotonic_ns()-starts
        vals=[];sums=0;wc=sc=0;bytes_=0
        start=time.monotonic_ns();cpu_start=time.process_time_ns()
        for i in range(N):
            t0=time.monotonic_ns()
            off=(i%2)*8192
            data[0:8]=i.to_bytes(8,'little')
            if mode=='append':
                assert os.write(fd,data)==data_size
                wc+=1;bytes_+=data_size
            elif mode in ('overwrite','shadow','ordered','direct'):
                assert os.pwrite(fd,data,off)==data_size
                wc+=1;bytes_+=data_size
                if mode=='ordered':ts=time.monotonic_ns();os.fdatasync(fd);sums+=time.monotonic_ns()-ts;sc+=1
                if mode in ('shadow','ordered'):
                    struct.pack_into('<Q',meta,0,i)
                    assert os.pwrite(fd,meta,16384+off)==4096
                    wc+=1;bytes_+=4096
            elif mode=='mmap':
                mapping[off:off+size]=data[:size]
                struct.pack_into('<Q',mapping,16384+off,i)
                bytes_+=size+8
            t=time.monotonic_ns()
            if mode=='mmap':mapping.flush()
            elif mode!='direct':os.fdatasync(fd)
            if mode!='direct':sums+=time.monotonic_ns()-t;sc+=1
            vals.append(time.monotonic_ns()-t0)
        wall=time.monotonic_ns()-start;cpu=time.process_time_ns()-cpu_start
        check=os.open(path,os.O_RDONLY)
        try:
            if mode=='append':
                payload=os.pread(check,N*size,0);assert len(payload)==N*size
                assert all(struct.unpack_from('<Q',payload,i*size)[0]==i for i in range(N))
            elif mode!='fdatasync_clean':
                for i in (N-1,N-2):
                    off=(i%2)*8192
                    assert int.from_bytes(os.pread(check,8,off),'little')==i
                    if mode in ('shadow','ordered','mmap'):assert int.from_bytes(os.pread(check,8,16384+off),'little')==i
        finally:os.close(check)
        return dict(site=site,location=location,mode=mode,rep=rep,value_bytes=size,n=N,data_write_bytes=bytes_,writes=wc,
                    sync_calls=sc,sum_sync_wall_ns=sums,wall_ns=wall,cpu_ns=cpu,setup_ns=setup,p50_p95_p99_ns=timing(vals),exact_end=True)
    finally:
        if mapping is not None:mapping.close()
        data.close();os.close(fd)
        path.unlink()
out=D/'device.jsonl'
with open(lock,'a') as lk,out.open('x') as o:
    for loc,path in locations.items():
        for rep in range(3):
            for size in (64,4096):
                for mode in random.Random(0x7400+rep+size).sample(modes,len(modes)):
                    fcntl.flock(lk,fcntl.LOCK_EX)
                    try:
                        t=trial(loc,path,mode,rep,size)
                    except OSError as e:
                        if mode!='direct' or e.errno not in (errno.EINVAL,errno.EOPNOTSUPP,errno.ENOTSUP):raise
                        t=dict(site=site,location=loc,mode=mode,rep=rep,value_bytes=size,unsupported=errno.errorcode[e.errno])
                    finally:fcntl.flock(lk,fcntl.LOCK_UN)
                    o.write(json.dumps(t,separators=(',',':'))+'\n');o.flush()
                    print(loc,rep,size,mode,t.get('p50_p95_p99_ns',t.get('unsupported')),flush=True)
identity['source_sha256']=hashlib.file_digest(Path(__file__).open('rb'),'sha256').hexdigest()
(D/'device-identity.json').write_text(json.dumps(identity,indent=2)+'\n')
print('DEVICE_DONE',identity,flush=True)

