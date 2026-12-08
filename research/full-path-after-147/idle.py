"""Check idle reactor parking, admission, incomplete input timeouts and dispatcher EOF."""
import argparse
import csv
import errno
import os
from pathlib import Path
import socket
import statistics
import subprocess
import tempfile
import time


def frame(*args):
    return b'*%d\r\n'%len(args)+b''.join(b'$%d\r\n'%len(a)+a+b'\r\n' for a in args)


class Server:
    def __init__(self, binary, cpus, env=None):
        self.p = subprocess.Popen(['taskset','-c',','.join(map(str,cpus)),binary,
                                   '127.0.0.1:0','16'], env=env,stdout=subprocess.PIPE)
        self.address=('127.0.0.1',int(self.p.stdout.readline().rsplit(b':',1)[-1]))
        tasks=Path('/proc',str(self.p.pid),'task')
        self.workers={d.joinpath('comm').read_text().strip():d for d in tasks.iterdir()
                      if d.joinpath('comm').read_text().startswith('nazo-io-')}
        assert len(self.workers)>=2, 'two independent workers required'

    def close(self):
        self.p.kill()
        self.p.wait()
        self.p.stdout.close()

    def sample(self):
        stats={}
        for who,d in self.workers.items():
            switches=int(next(l for l in (d/'status').read_text().splitlines()
                              if l.startswith('voluntary_ctxt_switches:')).split()[1])
            cpu=int((d/'schedstat').read_text().split()[0])
            stats[who]=switches,cpu
        return stats


def idle(binary, cpus):
    server=Server(binary,cpus)
    sockets=[]
    try:
        time.sleep(.07)
        before=server.sample()
        time.sleep(.70)
        after=server.sample()
        empty=[(s-before[n][0],c-before[n][1]) for n,(s,c) in after.items() if n!='nazo-io-0']
        main_switches=after['nazo-io-0'][0]-before['nazo-io-0'][0]
        start=time.monotonic_ns()
        for _ in range(16):
            sock=socket.create_connection(server.address,3)
            sockets.append(sock)
            sock.sendall(frame(b'PING'))
            with sock.makefile('rb') as reader:
                assert reader.readline()==b'+PONG\r\n'
        return (len(empty),sum(s for s,c in empty),sum(c for s,c in empty),
                main_switches,(time.monotonic_ns()-start)/16e3)
    finally:
        for s in sockets:s.close()
        server.close()



def active(binary, cpus):
    server=Server(binary,cpus)
    s=socket.create_connection(server.address,3)
    s.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
    depth,loops=32,2048
    req=frame(b'INCR',b'hot')*depth
    expected=[b''.join(b':%d\r\n'%v for v in range(i*depth+1,(i+1)*depth+1)) for i in range(loops)]
    clk=(~server.p.pid<<3)|2
    try:
        with s.makefile('rb',65536) as reader:
            def sample(wire,reply):
                s.sendall(wire)
                assert reader.read(len(reply))==reply
            t=time.monotonic_ns()
            cpu=time.clock_gettime_ns(clk)
            times=[]
            for reply in expected:
                tick=time.monotonic_ns()
                sample(req,reply)
                times.append(time.monotonic_ns()-tick)
            wall=time.monotonic_ns()-t
            used=time.clock_gettime_ns(clk)-cpu
            p99=lambda arr: sorted(arr)[(99*len(arr)+99)//100-1]/1000
            req=frame(b'PING')
            due=time.monotonic_ns()
            arrivals=[]
            service=[]
            for _ in range(256):
                due+=1_000_000
                time.sleep(max(0,due-time.monotonic_ns())/1e9)
                tick=time.monotonic_ns()
                sample(req,b'+PONG\r\n')
                end=time.monotonic_ns()
                arrivals.append(end-due)
                service.append(end-tick)
            return loops*depth*1e9/wall,used/(loops*depth),p99(times),p99(arrivals),p99(service)
    finally:
        s.close()
        server.close()


def incomplete(binary,cpus):
    server=Server(binary,cpus)
    sockets=[]
    try:
        for _ in range(8):
            s=socket.create_connection(server.address,3)
            sockets.append(s)
            s.sendall(b'*2\r\n$4\r\nPING\r\n$7\r\np')
            s.settimeout(15)
        start=time.monotonic()
        for s in sockets:assert s.recv(1)==b''
        elapsed=time.monotonic()-start
        assert 9 < elapsed < 15,elapsed
        print('incomplete requests expired',round(elapsed,3),flush=True)
    finally:
        for s in sockets:s.close()
        server.close()


def dispatcher_exit(binary,cpus,preload):
    with tempfile.TemporaryDirectory() as tmp:
        arm=Path(tmp)/'arm'
        hits=Path(tmp)/'hits'
        env=dict(os.environ,LD_PRELOAD=str(preload),NAZO_TEST_ARM=str(arm),NAZO_TEST_HITS=str(hits))
        server=Server(binary,cpus,env)
        try:
            # All workers are empty at this point. A fatal listener fault closes every wake writer.
            time.sleep(.10)
            arm.write_text(f'accept {errno.EBADF} 1')
            with socket.create_connection(server.address,2):pass
            assert server.p.wait(5)!=0
            assert hits.read_text().splitlines()==[f'accept {errno.EBADF}']
        finally:server.close()


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument('baseline')
    parser.add_argument('candidate')
    parser.add_argument('probe')
    args=parser.parse_args()
    cpus=sorted(os.sched_getaffinity(0))
    # Keep two service CPUs even on a two-CPU runner; running the client on the
    # final CPU does not affect the empty interval.
    service=cpus[:min(4,max(2,len(cpus)-1))]
    os.sched_setaffinity(0,{cpus[-1]})
    print('CPUs',service,'client',cpus[-1],flush=True)
    rows=[]
    with open('idle-windows.csv','w') as f:
        w=csv.writer(f)
        w.writerow(['round','arm','empty_workers','empty_switches','empty_cpu_ns','owner_switches','mean_connect_ping_us'])
        for i in range(6):
            arms=[('A',args.baseline),('B',args.candidate)]
            for name,exe in arms if i%4 in (0,3) else reversed(arms):
                row=idle(exe,service)
                w.writerow([i,name,*row]);rows.append([name,*row]);f.flush()
        for arm in ['A','B']:
            a=[r for r in rows if r[0]==arm]
            print(arm,'median empty-worker switches,CPU ns, owner switches, mean connect+ping us',
                  *[statistics.median(r[k] for r in a) for k in [2,3,4,5]],flush=True)
    with open('idle-active.csv','w') as f:
        wr=csv.writer(f)
        wr.writerow(['round','arm','incr_s','service_ns','batch_p99_us','ping_planned_p99_us','ping_rtt_p99_us'])
        results=[]
        for i in range(6):
            pair={}
            arms=[('A',args.baseline),('B',args.candidate)]
            for name,exe in arms if i%4 in (0,3) else reversed(arms):
                pair[name]=active(exe,service)
                wr.writerow([i,name,*pair[name]]);f.flush()
            results.append(pair)
        print('active B/A medians throughput CPU batch_p99 ping_planned_p99 ping_rtt_p99',
              *[round(statistics.median(p['B'][j]/p['A'][j] for p in results),3) for j in range(5)],flush=True)
    with tempfile.TemporaryDirectory() as td:
        so=Path(td)/'admission.so'
        # Also inject immediately after a blocked accept returns. The accepted socket
        # then closes in the probe before the dispatcher can assign it to a worker.
        source=Path(td)/'probe.c'
        code=Path(args.probe).read_text()
        for call in ['next(fd, addr, len, flags)', 'next(fd, addr, len)']:
            target='return '+call+';'
            assert code.count(target)==1
            code=code.replace(target,'int accepted = '+call+';\n'
                              '    if (accepted >= 0 && inject("accept")) {\n'
                              '        int saved = errno; close(accepted); errno = saved; return -1;\n'
                              '    }\n    return accepted;')
        source.write_text(code)
        subprocess.run(['cc','-shared','-fPIC','-O2',source,'-ldl','-o',so],check=True)
        for exe in [args.baseline,args.candidate]:
            dispatcher_exit(exe,service,so)
            incomplete(exe,service)

if __name__=='__main__':
    main()
