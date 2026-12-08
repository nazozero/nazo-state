"""Real RESP checkpoint admission. Called with instrumented BASE/HEAD release services,
output directory, and disk scratch. The first unpublished write pauses at the kernel boundary.
"""
from concurrent.futures import ThreadPoolExecutor
import csv
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time

A,B,OUT,ROOT=map(Path,sys.argv[1:])
CPUS=",".join(map(str,sorted(os.sched_getaffinity(0))[:4]))
C=r"""
#define _GNU_SOURCE
#include <unistd.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/uio.h>
static int once;
static int target(int fd){char p[64],s[4096];if(access(getenv("ARM"),F_OK))return 0;
    snprintf(p,sizeof(p),"/proc/self/fd/%d",fd);ssize_t n=readlink(p,s,sizeof(s)-1);
    if(n<1)return 0;s[n]=0;const char *e=strrchr(s,'/');return e && !strcmp(e,"/checkpoint.tmp");}
static void mark(const char *name){int fd=open(getenv(name),O_CREAT|O_WRONLY|O_APPEND,0600);
    if(fd<0)_exit(110);syscall(SYS_write,fd,"x",1);close(fd);}
static void hold(int fd){if(target(fd) && !__atomic_exchange_n(&once,1,__ATOMIC_SEQ_CST)){
    mark("HIT");for(int i=0;access(getenv("GO"),F_OK);i++){if(i>20000)_exit(112);usleep(1000);}
}}
ssize_t write(int fd,const void *b,size_t n){hold(fd);return syscall(SYS_write,fd,b,n);}
ssize_t writev(int fd,const struct iovec *v,int n){hold(fd);return syscall(SYS_writev,fd,v,n);}
int fsync(int fd){if(target(fd))mark("ROOT_SYNC");return syscall(SYS_fsync,fd);}
"""
def resp(*parts):
    return b"*%d\r\n"%len(parts)+b"".join(b"$%d\r\n"%len(x)+x+b"\r\n" for x in parts)

class Server:
    def __init__(self,exe,db,policy,env):
        self.p=subprocess.Popen(["taskset","-c",CPUS,exe,"127.0.0.1:0","16",db,policy],
                                env=env,stdout=subprocess.PIPE)
        self.port=int(self.p.stdout.readline().rsplit(b":",1)[1])
    def peer(self):
        s=socket.create_connection(("127.0.0.1",self.port),timeout=20)
        s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        f=s.makefile("rb")
        s.sendall(resp(b"PING"));assert f.readline()==b"+PONG\r\n"
        return s,f
    def close(self):
        self.p.kill();self.p.wait(timeout=5);self.p.stdout.close()

def check(d,exe,other,policy):
    db=d/"db"; plain=Server(exe,db,"write",os.environ);plain.close()
    options={**os.environ,"LD_PRELOAD":str(ROOT/"cut_tcp.so"),
             **{key:str(d/key) for key in ["ARM","GO","HIT","ROOT_SYNC","CUT_ENTERS"]}}
    srv=Server(exe,db,policy,options)
    peers=[srv.peer() for i in range(4)]
    def send(i,q,expected):
        s,f=peers[i];s.sendall(q);assert f.readline()==expected;return time.perf_counter_ns()
    size=512*1024
    try:
        for i in range(16):
            send(0,resp(b"SET",bytes([i]),bytes([i])*size),b"+OK\r\n")
        send(0,resp(b"NZSYNC"),b"+OK\r\n")
        (d/"ARM").touch()
        with ThreadPoolExecutor(4) as pool:
            cut=resp(b"NZCHECKPOINT");first=pool.submit(send,0,cut,b"+OK\r\n")
            end=time.monotonic()+10
            while not (d/"HIT").exists():
                assert time.monotonic()<end and srv.p.poll() is None
                time.sleep(.001)
            second=pool.submit(send,1,cut,b"+OK\r\n")
            ping=pool.submit(send,2,resp(b"PING"),b"+PONG\r\n")
            write=pool.submit(send,3,resp(b"SET",b"last",b"confirmed"),b"+OK\r\n")
            # In Write the second request remains in the single reactor. In Sync the
            # admission hook proves which physical checkpoint calls actually overlap.
            until=time.monotonic()+.065
            while time.monotonic()<until: time.sleep(.001)
            entered=(d/"CUT_ENTERS").stat().st_size
            assert not first.done() and not second.done() and not write.done()
            ping_free=int(ping.done())
            at=time.perf_counter_ns();(d/"GO").touch()
            tail=[f.result(timeout=15) for f in [first,second,ping,write]]
        send(0,resp(b"NZSYNC"),b"+OK\r\n")
    finally:
        (d/"GO").touch()
        for s,f in peers:s.close();f.close()
        srv.close()
    images=(d/"ROOT_SYNC").stat().st_size
    assert (d/"CUT_ENTERS").stat().st_size==2
    if policy=="write": assert (entered,images,ping_free)==(1,2,0)
    assert images in [1,2]
    check=Server(other,db,"write",os.environ)
    try:
        s,f=check.peer()
        for k,v in [(bytes([i]),bytes([i])*size) for i in range(16)]+[(b"last",b"confirmed")]:
            s.sendall(resp(b"GET",k));assert f.readline()==b"$%d\r\n"%len(v)
            assert f.read(len(v))==v and f.read(2)==b"\r\n"
        f.close();s.close()
    finally:
        check.close()
    return [entered,images,ping_free,*[round((val-at)/1000) for val in tail]]

(ROOT/"cut_tcp.c").write_text(C)
subprocess.run(["cc","-O2","-shared","-fPIC",ROOT/"cut_tcp.c","-o",ROOT/"cut_tcp.so"],check=True)
with (OUT/"tcp-checkpoint.csv").open("w",newline="") as o:
    w=csv.writer(o);w.writerow("round arm policy entered_before_release root_syncs ping_before_release first_us second_us ping_us write_us".split())
    for i in range(4):
        for policy in ["write","sync"]:
            for arm in ("AB" if i%2==0 else "BA"):
                with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
                    row=check(Path(tmp),A if arm=="A" else B,B if arm=="A" else A,policy)
                    if arm=="A": assert row[1]==2
                    if arm=="B" and row[0]==2: assert row[1]==1
                    w.writerow([i,arm,policy,*row]);o.flush()
