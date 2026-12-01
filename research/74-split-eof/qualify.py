import ctypes,errno,fcntl,json,os,platform,stat,struct,subprocess,sys,tempfile
from pathlib import Path
root=Path(sys.argv[1]); site=int(sys.argv[2]); libc=ctypes.CDLL(None,use_errno=True)
rows={'site':site,'kernel':platform.release(),'arch':platform.machine(),'mount':subprocess.check_output(['findmnt','-T',str(root),'-n','-o','FSTYPE,MAJ:MIN'],text=True).split()}
n=4*1024*1024
def extents(fd):
    a=bytearray(struct.pack('=QQIIII',0,2**64-1,1,0,16,0)+bytes(56*16))
    fcntl.ioctl(fd,0xc020660b,a,True)
    out=[]
    for i in range(struct.unpack_from('=QQIIII',a)[3]):
        pos,physical,length,_,_,flags,*_=struct.unpack_from('=QQQQQIIII',a,32+i*56)
        out.append((pos,physical,length,flags))
    return out
with tempfile.TemporaryDirectory(dir=root,prefix='nazo-eof-qual-') as x:
    x=Path(x)
    a=x/'a'; b=x/'b'
    a.write_bytes(b'a'*n+b'committed ledger data')
    b.write_bytes(b'b')
    afd=os.open(a,os.O_RDWR);bfd=os.open(b,os.O_RDWR)
    os.fsync(afd);os.fsync(bfd)
    st=os.fstat(afd)
    before=extents(afd)
    os.ftruncate(afd,n);os.fsync(afd)
    kept=extents(afd)
    rows['logical_tail_truncate']={'old_size':st.st_size,'new_size':os.fstat(afd).st_size,
        'prefix_block_mapping_preserved':[(p,phy) for p,phy,len,f in before if p<n]==[(p,phy) for p,phy,len,f in kept if p<n],
        'old_blocks':st.st_blocks,'new_blocks':os.fstat(afd).st_blocks}
    r=libc.renameat2(-100,bytes(a),-100,bytes(b),2)
    if r:rows['rename_exchange']={'errno':ctypes.get_errno()}
    else:
        d=os.open(x,os.O_RDONLY|os.O_DIRECTORY);os.fsync(d);os.close(d)
        assert a.stat().st_ino==os.fstat(bfd).st_ino and b.stat().st_ino==os.fstat(afd).st_ino
        rows['rename_exchange']={'ok':True}
    try:
        a2=os.open(x/'clone',os.O_CREAT|os.O_EXCL|os.O_RDWR,0o600)
        try:
            fcntl.ioctl(a2,0x40049409,afd)
            assert os.pread(a2,1,0)==b'a'
            rows['ficlone']={'ok':True}
        finally:os.close(a2)
    except OSError as e:rows['ficlone']={'errno':e.errno}
    dfd=os.open(x/'atomic',os.O_CREAT|os.O_EXCL|os.O_RDWR,0o600)
    try:
        os.pwrite(dfd,b'x'*4096,0);os.fdatasync(dfd)
        data=ctypes.create_string_buffer(8192)
        p=(ctypes.addressof(data)+4095)&~4095
        ctypes.memset(p,0x61,4096)
        iov=(ctypes.c_void_p*2)(p,4096)
        try:
            direct=os.open(x/'atomic',os.O_RDWR|os.O_DIRECT)
            try:
                libc.pwritev2.restype=ctypes.c_ssize_t
                r=libc.pwritev2(direct,iov,1,ctypes.c_int64(0),0x40)
                rows['rwf_atomic']={'return':r,'errno':ctypes.get_errno() if r<0 else None}
            finally:os.close(direct)
        except OSError as e:rows['rwf_atomic']={'errno':e.errno}
    finally:os.close(dfd)
    os.close(afd);os.close(bfd)
print(json.dumps(rows))
