"""Compare Write TCP on the same service CPUs and ext4 disk. Each window uses a fresh DB."""
import argparse
import concurrent.futures as cf
import contextlib
import csv
import math
import os
from pathlib import Path
import socket
import statistics as st
import subprocess
import sys
import tempfile
import threading
import time

def frame(*args):
    return b'*%d\r\n'%len(args) + b''.join(b'$%d\r\n'%len(x)+x+b'\r\n' for x in args)

@contextlib.contextmanager
def server(binary, db, cpus, limit=4):
    p = subprocess.Popen(['taskset','-c',cpus,binary,'127.0.0.1:0',str(limit),str(db),'write'],stdout=subprocess.PIPE)
    try:
        port = int(p.stdout.readline().decode().rsplit(':',1)[1])
        yield p, port
    finally:
        p.kill()
        p.communicate(timeout=5)

class Peer:
    def __init__(self,port):
        self.s = socket.create_connection(('127.0.0.1',port),5)
        self.s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
        self.r = self.s.makefile('rb')
    def call(self,req,expected):
        self.s.sendall(req)
        got=self.r.read(len(expected))
        assert got==expected,(got[:80],expected[:80])
    def close(self):
        self.r.close()
        self.s.close()

def cpu(pid):
    return time.clock_gettime_ns((~pid<<3)|2)

def run(binary,other,disk,cpus,mode,width,clients,pipe,loops):
    with tempfile.TemporaryDirectory(dir=disk) as temp:
        db=Path(temp)/'db'
        with server(binary,db,cpus) as (p,port):
            peers=[Peer(port) for _ in range(clients)]
            for peer in peers: peer.call(frame(b'PING'),b'+PONG\r\n')
            final=[]
            if mode=='cut':
                c,w=peers
                keys=[('k%d'%n).encode() for n in range(16)]
                blob=b'z'*(64*1024)
                put=b''.join(frame(b'SET',k,blob) for k in keys)
                for _ in range(width): c.call(put,b'+OK\r\n'*len(keys))
                c.call(frame(b'NZSYNC'),b'+OK\r\n')
                wal=db/'state.wal'
                inode=wal.stat().st_ino
                t=time.perf_counter_ns(); c.s.sendall(frame(b'NZCHECKPOINT'))
                until=time.monotonic()+5
                while wal.stat().st_ino==inode:
                    assert time.monotonic()<until
                send=time.perf_counter_ns()
                w.call(frame(b'MSET',b'x',b'one',b'y',b'two')+frame(b'DEL',keys[0]),b'+OK\r\n:1\r\n')
                ack=time.perf_counter_ns()
                assert c.r.readline()==b'+OK\r\n'
                end=time.perf_counter_ns()
                final=[(frame(b'MGET',b'x',b'y',keys[0]),b'*3\r\n$3\r\none\r\n$3\r\ntwo\r\n$-1\r\n')]
                result=(0,0,(ack-send)/1000,(end-t)/1000)
            else:
                value=b'z'*width
                start=threading.Barrier(clients+1)
                def drive(n):
                    key=('key%d'%n).encode()
                    if mode=='set':
                        a=frame(b'SET',key,value)*pipe; ok=b'+OK\r\n'*pipe
                    elif mode=='get':
                        peers[n].call(frame(b'SET',key,value),b'+OK\r\n')
                        a=frame(b'GET',key)*pipe; ok=(b'$%d\r\n'%width+value+b'\r\n')*pipe
                    start.wait()
                    lat=[]
                    for _ in range(loops):
                        t=time.perf_counter_ns()
                        peers[n].call(a,ok)
                        lat.append(time.perf_counter_ns()-t)
                    return lat
                with cf.ThreadPoolExecutor(clients) as ex:
                    fs=[ex.submit(drive,n) for n in range(clients)]
                    c0=cpu(p.pid); t0=time.perf_counter_ns(); start.wait()
                    samples=[ns for f in fs for ns in f.result()]
                    elapsed=time.perf_counter_ns()-t0; core=cpu(p.pid)-c0
                count=clients*loops*pipe
                result=(count*1e9/elapsed,core/count,sorted(samples)[math.ceil(.99*len(samples))-1]/1000,0)
                final=[(frame(b'GET',('key%d'%n).encode()),b'$%d\r\n'%width+value+b'\r\n') for n in range(clients)]
            peers[0].call(frame(b'NZSYNC'),b'+OK\r\n')
            for peer in peers: peer.close()
        with server(other,db,cpus) as (_,port):
            peer=Peer(port)
            for req,want in final: peer.call(req,want)
            peer.close()
        return result

if __name__=='__main__':
    p=argparse.ArgumentParser(__doc__); p.add_argument('a');p.add_argument('b');p.add_argument('disk');p.add_argument('cpus');p.add_argument('rounds',type=int)
    a=p.parse_args(); binaries={'A':a.a,'B':a.b,'X':a.a}
    wr=csv.writer(sys.stdout)
    wr.writerow(['round','arm','kind','width','clients','pipeline','batches','ops_s','cpu_ns_op','p99_us_or_writer_us','cut_return_observed_us'])
    cases=[('cut',64,2,1,1),('set',32,1,1,4096),('set',32,2,16,1024),('set',4096,2,16,384),('get',32,2,16,1024),('get',4096,2,16,384)]
    for rnd in range(a.rounds):
        order=['ABX','XBA','BAX','AXB','BXA','XAB'][rnd%6]
        for case in cases[::1 if rnd%2==0 else -1]:
            for arm in order:
                r=run(binaries[arm],a.b if arm!='B' else a.a,a.disk,a.cpus,*case)
                wr.writerow([rnd,arm,*case,*r]);sys.stdout.flush()
