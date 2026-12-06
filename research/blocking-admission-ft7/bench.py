from contextlib import contextmanager
from concurrent.futures import ThreadPoolExecutor
from threading import Barrier
from pathlib import Path
from tempfile import TemporaryDirectory
import hashlib,json,os,socket,struct,subprocess,sys,time
ROOT=Path(__file__).resolve().parent
os.sched_setaffinity(0,{361, 362, 363, 364})
def req(*a):
    return b'*%d\r\n'%len(a)+b''.join(b'$%d\r\n'%len(b)+b+b'\r\n' for b in a)
def counters(pid):
    row=Path(f'/proc/{pid}/stat').read_text().rsplit(')',1)[1].split()
    return [int(row[i]) for i in (7,11,12)]
def pss(pid):
    return int(next(row.split()[1] for row in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines() if row.startswith('Pss:')))
@contextmanager
def serve(arm, directory=None, trace=None, probe=None, fault=None, policy="sync"):
    env=os.environ.copy()
    if arm=='arena':
        env['GLIBC_TUNABLES']='glibc.malloc.mmap_threshold=1048576:glibc.malloc.trim_threshold=131072'
    if arm=='mmap':
        env['GLIBC_TUNABLES']='glibc.malloc.mmap_threshold=131072'
    if arm in ('jemalloc','jemalloc-purge'):
        env['LD_PRELOAD']='/lib/x86_64-linux-gnu/libjemalloc.so.2'
        if arm=='jemalloc-purge':
            env['MALLOC_CONF']='dirty_decay_ms:0,muzzy_decay_ms:0'
    if arm in ('off','lean-off','seg-off','lock-off'):
        env['NAZO_TEST_DISABLE_GROUP']='1'
    elif arm in ('on','lean-on','seg-on','lock-on'):
        env.pop('NAZO_TEST_DISABLE_GROUP',None)
    bin=ROOT/('shared-lock-bin' if arm in ('lock-on','lock-off') else 'segregated-bin' if arm in ('seg-on','seg-off') else 'lean-bin' if arm in ('lean-on','lean-off') else 'switch-bin' if arm in ('on','off') else f'{arm}-bin' if arm in ('gather','group','hotgroup','singlekey','filtered','fast','spare') else 'original-bin' if arm=='control' else 'base-bin')
    cmd=['taskset','-c','357,358,359,360',str(bin),'127.0.0.1:0','64']
    if probe:
        cmd[3:3]=['env',f'LD_PRELOAD={ROOT}/probe.so',f'NAZO_COUNTERS={probe}']
    if fault:
        cmd[3:3]=['env',f'NAZO_FAIL_AT={fault}','NAZO_HOLD_FIRST_MS=350']
    if directory:
        cmd += [str(directory),policy]
    if trace:
        cmd=['strace','-f','-qq','-ttt','-T','-e','trace=write,writev,fdatasync,fsync,mmap,munmap,madvise','-o',str(trace)]+cmd
    with subprocess.Popen(cmd,env=env,stdout=subprocess.PIPE,text=True) as p:
        child=p.pid
        try:
            endpoint=p.stdout.readline().strip()
            assert endpoint.startswith('127.0.0.1:'),endpoint
            if trace:
                child=int(Path(f'/proc/{p.pid}/task/{p.pid}/children').read_text().split()[0])
            yield child,int(endpoint.rsplit(':',1)[1])
        finally:
            os.kill(child,9)
            p.wait(timeout=10)
def client(port):
    c=socket.create_connection(('127.0.0.1',port),timeout=15)
    c.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
    return c
def write(c,f,command,value):
    c.sendall(command)
    assert f.readline()==value
def get(c,f,k,value):
    write(c,f,req(b'GET',k),b'$%d\r\n'%len(value))
    assert f.read(len(value)+2)==value+b'\r\n'
def read_wal(file,expected):
    data=file.read_bytes()
    assert data[:8]==b'NZSTATE1'
    i=8; seq=[]
    while i<len(data):
        size,invert,crc=struct.unpack_from('<QQI',data,i)
        assert size ^ invert == 2**64-1 and i+20+size<=len(data)
        frame=data[i+20:i+20+size]
        import zlib
        assert zlib.crc32(frame)==crc
        v=expected[frame[-1-expected['width']:-1][:8]]
        assert frame.endswith(v+b'\x00')
        seq.append(v[:8])
        i+=20+size
    assert len(seq)==len(expected)-1 and len(set(seq))==len(seq)
    return seq[-1],hashlib.sha256(data).hexdigest()
def quant(x):
    x=sorted(x)
    return [x[((len(x)*n+999)//1000)-1] for n in (500,950,990,999,1000)]
def sync(arm,width,shared,n,r,trace=None,probe=False,workers=4,policy="sync"):
    vals=[[struct.pack('<II',j,i)+bytes([j+1])*(width-8) for i in range(n)] for j in range(workers)]
    keys=[b'hot' if shared else b'key'+bytes([48+j]) for j in range(workers)]
    start=Barrier(workers+1)
    with TemporaryDirectory(dir=ROOT) as d:
        ctr=Path(d)/'probe.bin'
        with serve(arm,directory=d,trace=trace,probe=ctr if probe else None,policy=policy) as (pid,port):
            def writer(j):
                commands=[req(b'SET',keys[j],v) for v in vals[j]]
                with client(port) as c,c.makefile('rb') as f:
                    start.wait()
                    ts=[]
                    for cmd in commands:
                        t=time.perf_counter_ns()
                        write(c,f,cmd,b'+OK\r\n')
                        ts.append(time.perf_counter_ns()-t)
                    return ts
            with ThreadPoolExecutor(workers) as pool:
                jobs=[pool.submit(writer,j) for j in range(workers)]
                cpu0=time.clock_gettime_ns((~pid << 3) | 2); cl0=time.process_time_ns(); c0=counters(pid); t=time.perf_counter_ns(); start.wait()
                samples=[ns for job in jobs for ns in job.result()]
                wall=time.perf_counter_ns()-t
                cpu_ns=time.clock_gettime_ns((~pid << 3) | 2)-cpu0; client_ns=time.process_time_ns()-cl0; c1=counters(pid); mem=pss(pid)
            barrier_ns=None
            if policy=='write':
                with client(port) as c,c.makefile('rb') as f:
                    at=time.perf_counter_ns()
                    write(c,f,req(b'NZSYNC'),b'+OK\r\n')
                    barrier_ns=time.perf_counter_ns()-at
        probe_counts=struct.unpack('<QQQ',ctr.read_bytes()) if probe else None
        expected={v[:8]:v for armvals in vals for v in armvals}
        last,wal=read_wal(Path(d)/'state.wal',{'width':width,**expected})
        with serve(arm,directory=d,policy=policy) as (_,port),client(port) as c,c.makefile('rb') as f:
            if shared: get(c,f,keys[0],expected[last])
            else:
                for j in range(workers): get(c,f,keys[j],vals[j][-1])
    return dict(round=r,arm=arm,width=width,shared=shared,workers=workers,ops=len(samples),wall_ns=wall,quant_ns=quant(samples),server_cpu_ns=cpu_ns,client_cpu_ns=client_ns,process_delta=[b-a for a,b in zip(c0,c1)],pss_kib=mem,wal_sha256=wal,fdatasync=probe_counts,barrier_ns=barrier_ns,raw_ns=samples)
def delete(arm,width,keys_per_caller,r,trace=None):
    phases=[Barrier(5) for _ in range(3)]
    values=[bytes([j+1])*width for j in range(4)]
    with serve(arm,trace=trace) as (pid,port):
        def worker(j):
            keys=[b'd%02d%06d'%(j,i) for i in range(keys_per_caller)]
            with client(port) as c,c.makefile('rb') as f:
                for k in keys: write(c,f,req(b'SET',k,values[j]),b'+OK\r\n')
                for k in keys: get(c,f,k,values[j])
                phases[0].wait()
                phases[1].wait()
                result=[]
                for k in keys:
                    cmd=req(b'DEL',k)
                    t=time.perf_counter_ns()
                    write(c,f,cmd,b':1\r\n')
                    result.append(time.perf_counter_ns()-t)
                phases[2].wait()
                for k in keys: write(c,f,req(b'GET',k),b'$-1\r\n')
                return result
        with ThreadPoolExecutor(4) as pool:
            jobs=[pool.submit(worker,j) for j in range(4)]
            phases[0].wait()
            before=pss(pid); c0=counters(pid)
            t=time.perf_counter_ns(); phases[1].wait(); phases[2].wait()
            wall=time.perf_counter_ns()-t; c1=counters(pid); after=pss(pid)
            samples=[v for j in jobs for v in j.result()]
    return dict(round=r,arm=arm,width=width,ops=len(samples),wall_ns=wall,quant_ns=quant(samples),pss_before_kib=before,pss_after_kib=after,process_delta=[b-a for a,b in zip(c0,c1)],raw_ns=samples)
def order(r,arms):
    i=r//2%len(arms)
    x=arms[i:]+arms[:i]
    return x if r%2==0 else x[::-1]
if __name__=='__main__':
    panel=sys.argv[1]
    if panel=='trace':
        for arm in ['base','gather']:
            print(json.dumps(sync(arm,16384,True,32,0,ROOT/(arm+'-sync.strace'))),flush=True)
        for arm in ['base','arena','mmap']:
            print(json.dumps(delete(arm,524288,32,0,ROOT/(arm+'-delete.strace'))),flush=True)
    elif panel=='sync':
        for r in range(6):
            for width,shared in [(16384,True),(16384,False),(64,True),(64,False)]:
                for arm in order(r,['base','gather','control']):
                    print(json.dumps(sync(arm,width,shared,256,r)),flush=True)
    elif panel in ('groups','hotgroups','singlekey','filtered'):
        candidate={'hotgroups':'hotgroup','groups':'group','singlekey':'singlekey','filtered':'filtered'}[panel]
        for r in range(6):
            for workers,shared in ((4,True),(4,False),(1,True)):
                for arm in order(r,['base',candidate,'control']):
                    print(json.dumps(sync(arm,16384,shared,256,r,workers=workers)),flush=True)
    elif panel in ('probe','singlekey-probe'):
        arms=['base','gather','group','hotgroup'] if panel=='probe' else ['base','hotgroup','singlekey']
        for r in range(3):
            for arm in order(r,arms):
                print(json.dumps(sync(arm,16384,True,128,r,probe=True)),flush=True)
    elif panel=='fast':
        for r in range(8):
            for width,workers,shared in ((16384,4,True),(16384,4,False),(16384,1,True),(64,4,False),(64,1,True)):
                for arm in order(r,['base','control','fast']):
                    print(json.dumps(sync(arm,width,shared,384,r,workers=workers)),flush=True)
    elif panel=='lean':
        for r in range(6):
            for width,workers,shared in ((16384,4,True),(16384,4,False),(16384,1,True),(64,4,False)):
                for arm in order(r,['base','lean-off','lean-on']):
                    print(json.dumps(sync(arm,width,shared,256,r,workers=workers)),flush=True)
    elif panel=='switch':
        for r in range(6):
            for width,workers,shared in ((16384,4,True),(16384,4,False),(16384,1,True),(64,4,False)):
                for arm in order(r,['base','off','on']):
                    print(json.dumps(sync(arm,width,shared,256,r,workers=workers)),flush=True)
    elif panel=='delete':
        for r in range(6):
            for width in [524288,64]:
                for arm in order(r,['base','arena','mmap','control']):
                    print(json.dumps(delete(arm,width,128 if width>64 else 4096,r)),flush=True)
