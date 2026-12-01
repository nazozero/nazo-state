from pathlib import Path
import ctypes,errno,fcntl,json,os,struct,sys,tempfile,time

root=Path(sys.argv[1]);site=int(sys.argv[2]);PAGE=4096; WINDOW=8*1024*1024
libc=ctypes.CDLL(None,use_errno=True)
libc.fallocate.argtypes=(ctypes.c_int,ctypes.c_int,ctypes.c_int64,ctypes.c_int64)
FIEMAP=0xc020660b
def map_file(fd):
    slots=32
    buf=bytearray(struct.pack('=QQIIII',0,(1<<64)-1,1,0,slots,0)+bytes(56*slots))
    try:fcntl.ioctl(fd,FIEMAP,buf,True)
    except OSError as e:return {'map_errno':e.errno,'map_error':e.strerror}
    _,_,_,n,_,_=struct.unpack_from('=QQIIII',buf)
    m=[]
    for i in range(n):
        off,_,length,_,_,flags,*_=struct.unpack_from('=QQQQQIIII',buf,32+i*56)
        m.append(dict(at=off,bytes=length,unwritten=bool(flags&0x800),flags=flags))
    return {'map':m, 'written':sum(e['bytes'] for e in m if not e['unwritten'] and not e['flags'] & (2|4)),
            'unwritten':sum(e['bytes'] for e in m if e['unwritten'])}
def inspect(fd,label,t):
    st=os.fstat(fd)
    return dict(case=label,eof=st.st_size,allocated=st.st_blocks*512,elapsed_ns=time.monotonic_ns()-t,
                visible_after_eof=len(os.pread(fd,16,st.st_size)),**map_file(fd))
def allocate(fd,mode,offset,length):
    if libc.fallocate(fd,mode,offset,length):
        e=ctypes.get_errno()
        raise OSError(e,os.strerror(e))
rows=[]
with tempfile.TemporaryDirectory(dir=root,prefix='nazo-wal-geometry-') as temp:
    for arm in ('keep','keep_behind_eof','zero_keep','write_then_truncate','punch_keep','rewrite_after_truncate'):
        fd=os.open(Path(temp)/arm,os.O_RDWR|os.O_CREAT|os.O_EXCL,0o600)
        os.write(fd,b'NZSTATE1')
        os.fsync(fd)
        t=time.monotonic_ns()
        try:
            if arm=='keep':
                allocate(fd,1,0,WINDOW)
            elif arm=='keep_behind_eof':
                allocate(fd,1,PAGE,WINDOW)
            elif arm=='zero_keep':
                allocate(fd,1|16,PAGE,WINDOW)
            else:
                block=b'\xaa'*65536
                for at in range(0,WINDOW,len(block)):
                    if at==0:
                        block0=b'NZSTATE1'+block[8:]
                        assert os.pwrite(fd,block0,at)==len(block0)
                    else:
                        assert os.pwrite(fd,block,at)==len(block)
                os.fsync(fd)
                rows.append(inspect(fd,arm+'_prefilled',t))
                t=time.monotonic_ns()
                if arm=='punch_keep':
                    allocate(fd,1|2,PAGE,WINDOW-PAGE)
                else:
                    os.ftruncate(fd,8)
            os.fsync(fd)
            rows.append(inspect(fd,arm,t))
            if arm=='rewrite_after_truncate':
                allocate(fd,1,PAGE,WINDOW)
                os.fsync(fd)
                rows.append(inspect(fd,arm+'_rereserved',t))
        except OSError as e: rows.append(dict(case=arm,errno=e.errno,error=e.strerror))
        finally:os.close(fd)
print(json.dumps(dict(site=site,rows=rows)))
