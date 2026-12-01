from pathlib import Path
import fcntl,hashlib,json,os,random,struct,sys,tempfile,time,zlib
site=int(sys.argv[1]);root=Path(sys.argv[2]);out_dir=Path(__file__).resolve().parent
os.sched_setaffinity(0,{362 if site==1 else 254})
N=128; PAGE=4096; W=32
def encode(serial,start,length,check):
    b=struct.pack('<QQQI',serial,start,length,check)
    return b+struct.pack('<I',zlib.crc32(b))
def decode(b):
    if b==bytes(W):return None
    serial,offset,size,c,h=struct.unpack('<QQQII',b)
    assert h==zlib.crc32(b[:28]) and serial>0, 'invalid witness'
    return serial,offset,size,c
def prep(p,ranges):
    f=os.open(p,os.O_EXCL|os.O_CREAT|os.O_RDWR,0o600)
    for size,value in ranges:
        assert os.write(f,bytes([value])*size)==size
    os.fdatasync(f)
    return f
def put(f,b,offset):
    assert os.pwrite(f,b,offset)==len(b)
def study(root,mode,rep):
    ds=prep(root/'data',[(N*PAGE,45)])
    ws=prep(root/'witness',[(PAGE if mode!='same' else PAGE*3,0)])
    hs=prep(root/'frontier',[(PAGE*2,0)]) if mode=='separate' else ws
    off0=PAGE if mode=='same' else 0
    fd=os.open(root,os.O_RDONLY|os.O_DIRECTORY);os.fsync(fd);os.close(fd)
    d=[bytes([i])*PAGE for i in range(1,N+1)]
    committed=[]
    c0=time.process_time_ns();t0=time.monotonic_ns()
    for i,value in enumerate(d,1):
        here=(i-1)*PAGE
        put(ds,value,here)
        os.fdatasync(ds)
        mark=encode(i,here,PAGE,zlib.crc32(value))
        put(ws,mark,(i-1)*W)
        if mode=='separate': os.fdatasync(ws)
        if mode!='scan':
            # Each ACK implies both the immutable receipt and its separate
            # expected identity are stable. Page-aligned alternation avoids
            # overwriting the previous frontier during the next write.
            high=encode(i,(i-1)*W,W,zlib.crc32(mark[:28]))
            put(hs,high,off0+(i%2)*PAGE)
        os.fdatasync(hs)
        committed.append(mark)
    wall=time.monotonic_ns()-t0;cpu=time.process_time_ns()-c0
    assert os.pread(ds,PAGE,(N-1)*PAGE)==d[-1]
    if mode=='scan':
        read_bytes=N*W
        original=os.pread(ws,read_bytes,0)
        assert original==b''.join(committed)
    else:
        read_bytes=3*W
        winner=max(decode(os.pread(hs,W,at+off0)) for at in (0,PAGE))
        serial,at,sz,c=winner
        assert serial==N and sz==W and zlib.crc32(os.pread(ws,sz,at)[:28])==c
    # Fault A destroys the last ACKed locator. Fault B restores every affected
    # high-water location to its exact value just before that ACK.
    put(ws,bytes(W),(N-1)*W);os.fdatasync(ws)
    if mode=='scan':
        detects=False
        survivor=os.pread(ws,N*W,0)
        assert survivor == b''.join(committed[:-1])+bytes(W)
        whole_domain_indistinguishable=True
    else:
        detects=zlib.crc32(os.pread(ws,sz,at)[:28])!=c
        assert detects
        fallback=encode(N-2,(N-3)*W,W,zlib.crc32(committed[-3][:28]))
        put(hs,fallback,off0+(N%2)*PAGE);os.fdatasync(hs)
        winner=max(decode(os.pread(hs,W,at+off0)) for at in (0,PAGE))
        serial,at,sz,c=winner
        whole_domain_indistinguishable=serial==N-1 and zlib.crc32(os.pread(ws,sz,at)[:28])==c
        assert whole_domain_indistinguishable
    for fd in sorted(set((ds,ws,hs))):os.close(fd)
    return dict(site=site,rep=rep,mode=mode,n=N,wall_ns=wall,cpu_ns=cpu,
        bytes_per_record=PAGE+W*(1+(mode!='scan')),syncs_per_record=2+(mode=='separate'),
        locator_read_bytes=read_bytes,detects_missing_only_witness=detects,
        all_evidence_rolled_back_is_indistinguishable=whole_domain_indistinguishable)
with open('/tmp/nazo-state-round5-timing.lock','a') as l,open(out_dir/'frontier-v2.jsonl','x') as out:
    for rep in range(3):
        for m in random.Random(1457+rep).sample(('scan','same','separate'),3):
            fcntl.flock(l,fcntl.LOCK_EX)
            with tempfile.TemporaryDirectory(dir=root,prefix='nazo74-frontier-') as d:
                row=study(Path(d),m,rep)
            fcntl.flock(l,fcntl.LOCK_UN)
            out.write(json.dumps(row)+'\n');out.flush()
print('FRONTIER_DONE',site)
