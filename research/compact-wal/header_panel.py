"""Physical ordinary-WAL framing panel. Linux, two binaries, ext4 directory, output.csv."""
from pathlib import Path
import csv,itertools,os,shutil,socket,statistics,struct,subprocess,sys,tempfile,time,zlib
A,B,DISK,OUT=map(Path,sys.argv[1:5]); DISK.mkdir(parents=True,exist_ok=True)
cpus=sorted(os.sched_getaffinity(0));cpu=cpus[0]
def resp(*parts):
    return b"*%d\r\n"%len(parts)+b"".join(b"$%d\r\n"%len(x)+x+b"\r\n" for x in parts)
class Server:
    def __init__(self,exe,db,mode,env):
        self.p=subprocess.Popen(['taskset','-c',str(cpu),exe,'127.0.0.1:0','1',db,mode],stdout=subprocess.PIPE,stderr=subprocess.PIPE,env=env)
        port=int(self.p.stdout.readline().strip().rsplit(b':',1)[1]);self.s=socket.create_connection(('127.0.0.1',port),timeout=15)
        self.f=self.s.makefile('rb',buffering=65536);self.x(resp(b'PING'),b'+PONG\r\n')
    def x(self,req,expected):
        self.s.sendall(req);assert self.f.read(len(expected))==expected
    def stop(self):
        self.f.close();self.s.close();self.p.kill();self.p.wait()
def parse(data):
    size=len(data); i=8; cnt=0; bodybytes=0; headers=0
    magic=data[:8];assert magic in (b'NZSTATE1',b'NZSTATE2')
    while i<size:
        if magic==b'NZSTATE1' or data[i]==255:
            extra=2 if magic==b'NZSTATE2' else 0
            if extra:assert data[i:i+2]==bytes([255,0])
            n,inv,crc=struct.unpack_from('<QQI',data,i+extra);assert inv==n^((1<<64)-1);hlen=extra+20
        else:
            n,inv,crc=struct.unpack_from('<BBI',data,i);assert inv==255-n;hlen=6
        i+=hlen;assert i+n<=size;assert zlib.crc32(data[i:i+n])==crc
        i+=n;cnt+=1;bodybytes+=n;headers+=hlen
    assert i==size
    return cnt,bodybytes,headers
def keys(n):return [b'k%06d'%i for i in range(n)]
def batches(cmds,k):return [b''.join(cmds[i:i+k]) for i in range(0,len(cmds),k)]
def kcycle(exe,mode,op,db,batches_n,hook=None):
    env=dict(os.environ)
    if hook:env.update(LD_PRELOAD=str(hook),NAZO_CUT_ARM=str(db/'armed'),NAZO_CUT_SYNCS=str(db/'syncs'))
    srv=Server(exe,db,mode,env);log=db/'state.wal'
    p=16 if op!='SET64K' else 1
    n=p*batches_n
    try:
        ks=keys(n if op=="DEL" else p)
        seed=(b'-17' if op=='INCR' else b'x');pre=batches([resp(b'SET',k,seed) for k in ks],p)
        for q in pre:srv.x(q,b'+OK\r\n'*p)
        srv.x(resp(b'NZSYNC'),b'+OK\r\n')
        before=log.read_bytes(); start_frames,bb,bh=parse(before)
        reqs=[];acks=[]
        for i in range(batches_n):
            if op=='DEL': q=b''.join(resp(b'DEL',k) for k in ks[i*p:(i+1)*p]); answer=b':1\r\n'*p
            elif op=='INCR':q=b''.join(resp(b'INCR',k) for k in ks);answer=(b':%d\r\n'%(i-16))*p
            else:q=resp(b'SET',ks[0],bytes([i%251])*65536);answer=b'+OK\r\n'
            reqs.append(q);acks.append(answer)
        clk=(~srv.p.pid<<3)|2
        (db/'armed').touch(); t0=time.monotonic_ns();c0=time.clock_gettime_ns(clk);samples=[]
        for q,a in zip(reqs,acks):
            t=time.monotonic_ns();srv.x(q,a);samples.append(time.monotonic_ns()-t)
        c1=time.clock_gettime_ns(clk);t1=time.monotonic_ns();(db/'armed').unlink()
        srv.x(resp(b'NZSYNC'),b'+OK\r\n')
        after=log.read_bytes();frames,body,heads=parse(after)
        assert frames-start_frames==n
        del after,before
        data=(n,(t1-t0)/n,(c1-c0)/n,sorted(samples)[(batches_n*99+99)//100-1],frames-start_frames,body-bb,heads-bh)
    finally:srv.stop()
    srv=Server(exe,db,mode,env)
    try:
        if op=='INCR':
            val=str(batches_n-17).encode();v=b'$%d\r\n'%len(val)+val+b'\r\n'
            for k in ks:srv.x(resp(b'GET',k),v)
        elif op=='DEL':
            for ks16 in [ks[i:i+16] for i in range(0,n,16)]:srv.x(resp(b'MGET',*ks16),b'*16\r\n'+b'$-1\r\n'*16)
        else:
            final=bytes([(batches_n-1)%251])*65536;srv.x(resp(b'GET',ks[0]),b'$65536\r\n'+final+b'\r\n')
    finally:srv.stop()
    return data
HOOK=r"""
#define _GNU_SOURCE
#include <unistd.h>
#include <stdlib.h>
#include <fcntl.h>
#include <string.h>
#include <stdio.h>
#include <sys/syscall.h>
int fdatasync(int fd){
 if(!access(getenv("NAZO_CUT_ARM"),F_OK)){char path[64],full[2048];snprintf(path,64,"/proc/self/fd/%d",fd);
 int n=readlink(path,full,sizeof(full)-1);if(n>9){full[n]=0;if(!strcmp(full+n-10,"/state.wal")){
 int f=open(getenv("NAZO_CUT_SYNCS"),O_WRONLY|O_CREAT|O_APPEND,0600);if(f<0)_exit(101);write(f,"x",1);close(f);}}}
 return syscall(SYS_fdatasync,fd);
}
"""
def main():
    assert A.is_absolute() and B.is_absolute()
    arms={'A':A,'X':A,'B':B}
    os.sched_setaffinity(0,{cpus[-1]})
    shapes=[(mode,op) for mode in ['write-group','sync-group'] for op in ('INCR','DEL','SET64K')]
    with OUT.open('w',buffering=1) as f:
        w=csv.writer(f);w.writerow('round arm mode op calls wall_ns_op cpu_ns_op batch_p99_ns frames payload_bytes header_bytes'.split())
        for iteration,order in enumerate(itertools.permutations(arms)):
            for mode,op in shapes[::1 if iteration%2==0 else -1]:
                count=(512 if mode=='write-group' else 160) if op!='SET64K' else 96
                for a in order:
                    with tempfile.TemporaryDirectory(dir=DISK) as db:
                        data=kcycle(arms[a],mode,op,Path(db),count)
                        w.writerow([iteration,a,mode,op,*data])
    with tempfile.TemporaryDirectory() as tmp:
        tmp=Path(tmp);(tmp/'probe.c').write_text(HOOK);so=tmp/'probe.so'
        subprocess.run(['cc','-shared','-fPIC','-O2',tmp/'probe.c','-o',so],check=True)
        for arm in ['A','B']:
            for mode,op in shapes:
                with tempfile.TemporaryDirectory(dir=DISK) as db:
                    d=Path(db);out=kcycle(arms[arm],mode,op,d,16,so)
                    path=d/'syncs';count=path.stat().st_size if path.exists() else 0
                    assert count==(16 if mode=='sync-group' else 0),(mode,op,count)
                    before=(d/'state.wal').read_bytes()
                    old=subprocess.run([B if arm=='A' else A,'127.0.0.1:0','1',d,mode],capture_output=True,timeout=5)
                    assert old.returncode!=0 and (d/'state.wal').read_bytes()==before
                    print('HEADER_AUDIT',arm,mode,op,'frames/body/header',*out[-3:],'syncs',count,'cross_rejected',flush=True)
    rows=list(csv.DictReader(OUT.open()))
    for m,op in shapes:
        xs=[x for x in rows if x['mode']==m and x['op']==op]
        print('HEADER',m,op,end=' ')
        for c in ['wall_ns_op','cpu_ns_op','batch_p99_ns','payload_bytes','header_bytes']:
            ratios=[]
            for i in range(6):
                r={x['arm']:float(x[c]) for x in xs if x['round']==str(i)}
                ratios.append(r['B']/(r['A']*r['X'])**.5)
            print(c,round(statistics.median(ratios),4),end=' ')
        print(flush=True)
if __name__=='__main__':main()
