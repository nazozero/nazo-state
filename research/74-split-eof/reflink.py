from pathlib import Path
import fcntl,json,os,struct,sys,tempfile,time

site=int(sys.argv[1]);root=Path(sys.argv[2])
PAGE=4096;SIZE=2*1024*1024

def at(fd,pos):
    b=bytearray(struct.pack('=QQIIII',pos,PAGE,1,0,8,0)+bytes(56*8))
    fcntl.ioctl(fd,0xc020660b,b,True)
    assert struct.unpack_from('=QQIIII',b)[3]==1
    offset,physical,size,_,_,flags,*_=struct.unpack_from('=QQQQQIIII',b,32)
    assert offset<=pos<offset+size
    return physical+pos-offset,flags

with open('/tmp/nazo-state-round5-timing.lock','a') as lock,tempfile.TemporaryDirectory(dir=root,prefix='nazo-reflink-diag-') as tmp:
    fcntl.flock(lock,fcntl.LOCK_EX)
    p=Path(tmp)
    source=os.open(p/'source',os.O_CREAT|os.O_EXCL|os.O_RDWR,0o600)
    target=os.open(p/'clone',os.O_CREAT|os.O_EXCL|os.O_RDWR,0o600)
    template=b'\xa7'*65536
    for _ in range(SIZE//len(template)):assert os.write(source,template)==len(template)
    os.fsync(source)
    t=time.monotonic_ns()
    fcntl.ioctl(target,0x40049409,source)
    os.fsync(target)
    setup=time.monotonic_ns()-t
    pivot=SIZE//2
    before_source=at(source,pivot);before_clone=at(target,pivot)
    assert before_source[0]==before_clone[0]
    t=time.monotonic_ns()
    assert os.pwrite(target,b'\x5c'*PAGE,pivot)==PAGE
    os.fdatasync(target)
    write=time.monotonic_ns()-t
    actual_source=at(source,pivot);actual_clone=at(target,pivot)
    assert actual_source[0]!=actual_clone[0] and actual_source[0]==before_source[0]
    assert os.pread(source,PAGE,pivot)==b'\xa7'*PAGE
    assert os.pread(target,PAGE,pivot)==b'\x5c'*PAGE
    row=dict(site=site,setup_ns=setup,first_cow_write_ns=write,shared_before=bool(before_clone[1]&0x2000),
             private_after=not bool(actual_clone[1]&0x2000),private_mapping_changed=True,
             source_bytes=os.fstat(source).st_size,clone_eof=os.fstat(target).st_size)
    os.close(source);os.close(target)
print(json.dumps(row))
