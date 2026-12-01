from pathlib import Path
import fcntl,json,os,random,struct,subprocess,sys,tempfile,time,zlib
from panel import BIN, D, ROOT, SITE, LOCK, command

CASES=[(1,64,100,256),(4,64,100,512),(1,4096,100,256),(4,4096,100,512),
       (4,64,50,1024),(4,4096,20,1024),(4,4096,50,1024)]
PAGE=4096
def unpack(path,marks):
    stream=path.read_bytes()
    assert stream[:8]==b'NZSTATE1' and marks[-1]==len(stream)
    offset=8;batches=[]
    for end in marks:
        frames=[]
        while offset<end:
            n,inv,check=struct.unpack_from('<QQI',stream,offset)
            assert n^inv==(1<<64)-1
            boundary=offset+20+n
            header,payload=stream[offset:offset+20],stream[offset+20:boundary]
            assert zlib.crc32(payload)==check
            frames.append((header,payload))
            offset=boundary
        assert offset==end
        batches.append(frames)
    return stream,batches

def syncdir(root):
    fd=os.open(root,os.O_RDONLY|os.O_DIRECTORY)
    try:os.fsync(fd)
    finally:os.close(fd)

def play(path,arm,stream,batches):
    init_t=time.monotonic_ns();init_c=time.process_time_ns()
    fd=os.open(path,os.O_RDWR|os.O_CREAT|os.O_EXCL,0o600)
    os.write(fd,stream[:8])
    padded=((len(stream)+PAGE-1)//PAGE)*PAGE
    initialized=0
    if arm=='prefilled':
        at=8
        block=bytes([0x5c])*65536
        while at<padded:
            n=os.write(fd,block[:min(len(block),padded-at)])
            assert n>0
            at+=n
        initialized=padded-8
    os.fsync(fd);syncdir(path.parent)
    init_ns=time.monotonic_ns()-init_t;init_cpu_ns=time.process_time_ns()-init_c
    os.lseek(fd,8,os.SEEK_SET)
    t=time.monotonic_ns();c=time.process_time_ns()
    for group in batches:
        for head,value in group:
            assert os.write(fd,head)==len(head)
            assert os.write(fd,value)==len(value)
        os.fdatasync(fd)
    wall_ns=time.monotonic_ns()-t;cpu_ns=time.process_time_ns()-c
    assert os.pread(fd,len(stream),0)==stream
    a=os.fstat(fd);os.close(fd)
    return dict(arm=arm,wall_ns=wall_ns,cpu_ns=cpu_ns,init_ns=init_ns,init_cpu_ns=init_cpu_ns,
        allocated_bytes=a.st_blocks*512,visible_length=a.st_size,prefill_write_bytes=initialized)

with open(LOCK,'a') as lock,open(D/'replay.jsonl','x') as out:
    for case in CASES:
        # Capture the real WAL/actual naturally admitted batch ends. Timed replay
        # has no application, queuing, ACK or recovery contract.
        fcntl.flock(lock,fcntl.LOCK_EX)
        with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-wal-replay-') as temp:
            folder=Path(temp)
            log=folder/'ends'
            p=subprocess.run(command('capture',folder/'source',case,1774),check=True,capture_output=True,text=True,
                env=os.environ|{'NAZO_WAL_RESERVE_BYTES':'0','LD_PRELOAD':str(D/'probe.so'),'NAZO_WAL_CAPTURE':str(log)},timeout=20)
            shape=json.loads(p.stdout)
            marks=[i[0] for i in struct.iter_unpack('=Q',log.read_bytes())]
            stream,batches=unpack(folder/'source'/'state.wal',marks)
            n=sum(map(len,batches))
            assert n==256+shape['first']['writes']==shape['frames']
            for rep in range(3):
                order=('append','prefilled') if (rep+SITE)%2 else ('prefilled','append')
                for arm in order:
                    r=play(folder/f'{rep}-{arm}',arm,stream,batches)
                    out.write(json.dumps(r|dict(site=SITE,case=case,rep=rep,frames=n,batches=len(batches),
                        first_writes=shape['first']['writes'],batch_min=min(map(len,batches)),
                        batch_max=max(map(len,batches)),wal_bytes=len(stream)))+'\n')
                    out.flush()
        fcntl.flock(lock,fcntl.LOCK_UN)
print('REPLAY_DONE',SITE)
