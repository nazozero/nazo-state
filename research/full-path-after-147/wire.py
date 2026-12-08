import csv,itertools,math,os,pathlib,random,socket,statistics,sys,time
from pathlib import Path
home=Path.cwd()
sys.path.insert(0,str(home/'research/full-path-after-139'))
import mget_peer as peer
base,head,valkey=sys.argv[1:]
cpus=sorted(os.sched_getaffinity(0)); server=str(cpus[0]); os.sched_setaffinity(0,{cpus[-1]})
arms=dict(A=base,B=head,V=valkey)
N=1<<20
def item(i):
    k=i.to_bytes(8,'little');return k,k*(2048 if i%1024==0 else 8)
def bulk(v):return b'$%d\r\n'%len(v)+v+b'\r\n'
seeds=[b''.join(peer.frame([b'SET',*item(i)]) for i in range(j,j+256)) for j in range(0,N,256)]
rng=random.Random(148)
query=[]
for _ in range(1536):
    frames=[];results=[]
    for j in range(8):
        kv=[item(rng.randrange(N)) for _ in range(8)]
        frames.append(peer.frame([b'MGET',*(k for k,v in kv)]))
        results.append(b'*8\r\n'+b''.join(bulk(v) for k,v in kv))
    query.append((b''.join(frames),b''.join(results)))
kv=[(f'large-{i}'.encode(),bytes([i])*524288) for i in range(8)]
puts=b''.join(peer.frame([b'SET',k,v]) for k,v in kv)
def exercise(sock,shape,pid):
    sock.setsockopt(socket.IPPROTO_TCP,socket.TCP_NODELAY,1)
    with sock.makefile('rb',buffering=65536) as f:
        def exchange(req,expected):
            sock.sendall(req);assert f.read(len(expected))==expected
        if shape=='million':
            for block in seeds:exchange(block,b'+OK\r\n'*256)
            for q,e in query[:32]:exchange(q,e)
            count=len(query);units=count*8
        else:
            req=b''.join(peer.frame([shape.encode(),k]) for k,v in kv)
            rep=(b':1\r\n'*8) if shape=='DEL' else b''.join(bulk(v) for k,v in kv)
            for _ in range(16):exchange(puts,b'+OK\r\n'*8);exchange(req,rep)
            count=240;units=count*8
        pss=int(next(l for l in Path(f'/proc/{pid}/smaps_rollup').read_text().splitlines() if l.startswith('Pss:')).split()[1])
        cpu=lambda:time.clock_gettime_ns((~pid<<3)|2)
        core=cpu();start=time.monotonic_ns();samples=[]
        for i in range(count):
            t=time.monotonic_ns()
            if shape=='million':exchange(*query[i])
            else:exchange(puts,b'+OK\r\n'*8);exchange(req,rep)
            samples.append(time.monotonic_ns()-t)
        wall=time.monotonic_ns()-start;core=cpu()-core
        return [units*1e9/wall,core/units,sorted(samples)[math.ceil(.99*count)-1]/1000,pss]
peer.workload=exercise
rows=[]
with open('wire-windows.csv','w',buffering=1) as out:
    w=csv.writer(out);w.writerow(['round','arm','shape','units_s','cpu_ns_unit','batch_p99_us','pss_kib'])
    for r,order in enumerate(('ABV','VBA','BAV','AVB','VAB','BVA')):
        for shape in ('million','DEL','GETDEL'):
            for arm in order:
                data=peer.run(arm,arms[arm],server,shape)
                w.writerow([r,arm,shape,*data]);rows.append((r,arm,shape,data))
for shape in ('million','DEL','GETDEL'):
    group=[x for x in rows if x[2]==shape]
    for arm in 'ABV':
        curr=[x for x in group if x[1]==arm];a=[x for x in group if x[1]=='A']
        print('WIRE_RESULT',shape,arm,'QPS/CPU_NS/P99_US/PSS_KIB',*[round(statistics.median(x[-1][i] for x in curr),2) for i in range(4)],'paired_to_A',*[round(statistics.median(x[-1][i]/y[-1][i] for x,y in zip(curr,a)),4) for i in range(4)],flush=True)
