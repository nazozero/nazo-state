"""Independent large-key controls, fresh Memory service per arm/pair."""
import argparse, hashlib, json, math, os, socket, sys, time
from pathlib import Path

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument('baseline');ap.add_argument('candidate');ap.add_argument('harness');ap.add_argument('--ops',type=int,default=256)
    ap.add_argument('--server',type=int,default=7);ap.add_argument('--client',type=int,default=8)
    a=ap.parse_args()
    sys.path.insert(0,a.harness)
    from server_harness import server,frame
    os.sched_setaffinity(0,{a.client})
    for r in range(4):
        for name in (['base','candidate'] if r%2==0 else ['candidate','base']):
            exe=str(Path(a.baseline if name=='base' else a.candidate).resolve())
            with server('nazo',exe,a.server) as (addr,p),socket.create_connection(addr) as sock,sock.makefile('rb') as inp:
                sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
                for shape,distinct,size,prefix in [('alternating',2,8192,False),('repeated8',8,8192,False),('distinct',63,8192,False),('shared_prefix',63,8192,True)]:
                    keys=[(b'z'*(size-2)+bytes([0,i]) if prefix else bytes([i])*(size-1)+b'z') for i in range(distinct)]
                    for k in keys[::2]:
                        sock.sendall(frame(b'SET',k,b'x'));assert inp.readline()==b'+OK\r\n'
                    query=frame(b'EXISTS',*(keys[i%distinct] for i in range(63)))
                    expect=b':32\r\n'
                    for _ in range(8):
                        sock.sendall(query);assert inp.readline()==expect
                    samples=[]
                    clock=(~p.pid<<3)|2
                    cpu=time.clock_gettime_ns(clock);wall=time.perf_counter_ns();client=time.process_time_ns()
                    for _ in range(a.ops):
                        t=time.perf_counter_ns();sock.sendall(query);assert inp.readline()==expect;samples.append(time.perf_counter_ns()-t)
                    elapsed=time.perf_counter_ns()-wall
                    cpu=time.clock_gettime_ns(clock)-cpu;client=time.process_time_ns()-client
                    samples.sort()
                    print(json.dumps(dict(round=r+1,arm=name,shape=shape,ops=a.ops,bytes=len(query),
                        elapsed_ns=elapsed,server_cpu_ns=cpu,client_cpu_ns=client,
                        p95_ns=samples[math.ceil(.95*a.ops)-1],p99_ns=samples[math.ceil(.99*a.ops)-1],
                        sha256=hashlib.sha256(Path(exe).read_bytes()).hexdigest())),flush=True)
if __name__=='__main__':main()
