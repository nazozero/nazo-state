"""One-off Linux comparison of main and PR 196. Synthetic data only."""
from contextlib import contextmanager, ExitStack
import itertools
import json
import os
from pathlib import Path
import shutil
import socket
from statistics import median
import subprocess as sp
import sys
from tempfile import TemporaryDirectory
import threading

HERE=Path(__file__).resolve().parent
TARGET='x86_64-unknown-linux-gnu'


def build(side):
    root=Path(side).resolve()
    sys.path.insert(0,str(root/'tools/pgo'))
    import release
    assert release.ROOT.resolve()==root
    tools=Path(release.output('rustc','--print','sysroot').strip())/'lib/rustlib'/TARGET/'bin'
    os.environ['PATH']=str(tools)+os.pathsep+os.environ['PATH']
    with TemporaryDirectory(dir=Path.cwd()) as tmp:
        work=Path(tmp)
        server=release.build(work,TARGET,False)
        if server!=work/'optimized':
            raise RuntimeError('P2 ordering was not applied')
        release.smoke(server,work)
        shutil.copy2(server,side+'.server')
        dest=work/'use'/TARGET/'release'
        dirs=list((dest/'build').glob('*/*/out'))+list((work/'use/release/build').glob('*/*/out'))
        if (dest/'deps').exists():
            dirs.extend([dest/'deps',work/'use/release/deps'])
        args=['rustc','--edition=2024','-Copt-level=3','-Cdebuginfo=0']
        for crate in ['nazo_state','nazo_state_server']:
            libs=[p for d in dirs for p in d.glob('lib'+crate+'-*.rlib')]
            assert len(libs)==1,libs
            args+=['--extern',crate+'='+str(libs[0])]
        args+=['-Ldependency='+str(d) for d in dirs]
        sp.run(args+[str(HERE/'probe196.rs'),'-o',side+'.probe'],check=True)
    print('Built',side,flush=True)


def bulk(v):
    if not isinstance(v,bytes):
        v=str(v).encode()
    return b'$%d\r\n'%len(v)+v+b'\r\n'


def frame(*args):
    return b'*%d\r\n'%len(args)+b''.join(map(bulk,args))


def packets(name,i,pipeline):
    key='get'+str(i)
    w='put'+str(i)
    value=b'x'*(4096 if '4K' in name else 64)
    ok=b'+OK\r\n'
    setup=frame('SET',key,value)
    ans=ok
    if name=='TRACK':
        setup+=frame('CLIENT','TRACKING','ON')
        ans+=ok
    elif name=='HSET':
        setup+=frame('HSET',w,'f',value)
        ans+=b':1\r\n'
    elif name=='SINTER':
        for k in ('a','b'):
            setup+=frame('SADD',k,'z',*[k+str(j) for j in range(63)])
            ans+=b':64\r\n'
    elif name=='HOT':
        setup+=frame('CONFIG','SET','slowlog-log-slower-than',0)+frame('HOTKEYS','START','METRICS',1,'NET')
        ans+=ok*2
    yield setup
    yield ans
    writes=0
    for b in range(10):
        q=r=b''
        for j in range(b*pipeline,(b+1)*pipeline):
            if name in ['GET','GET4K','TRACK'] or name=='MIX' and j%5!=4:
                q+=frame('GET',key)
                r+=bulk(value)
            elif name=='SINTER':
                q+=frame('SINTER','a','b')
                r+=b'*1\r\n'+bulk('z')
            else:
                v=(b'y' if writes%2 else b'z')+value[1:]
                writes+=1
                if name=='HSET':
                    q+=frame('HSET',w,'f',v)
                    r+=b':0\r\n'
                elif name=='MSET':
                    q+=frame('MSET',w,v,'second',v)
                    r+=ok
                else:
                    q+=frame('SET',w,v)
                    r+=ok
        yield q
        yield r


def snapshot(pid):
    root=Path('/proc')/str(pid)
    cpu=sum(int(p.read_text().split()[0]) for p in (root/'task').glob('*/schedstat'))
    mem={l.split(':')[0]:int(l.split()[1]) for l in (root/'smaps_rollup').read_text().splitlines()[1:] if ':' in l}
    return cpu,mem['Pss_Anon'],mem['Pss_File'],mem['Private_Clean']+mem['Private_Dirty']


def drain(sock):
    try:
        while sock.recv(65536):
            pass
    except OSError:
        pass


@contextmanager
def client(side,mode,case,p,c,cores):
    with TemporaryDirectory() as tmp, ExitStack() as stack:
        options=[] if mode=='memory' else [str(Path(tmp)/'db'),'--appendfsync',mode,'--ack-after-write','yes' if mode=='always' else 'no']
        cmd=['taskset','-c',cores[0],str(Path(side+'.server').resolve()),'127.0.0.1:0','64',*options]
        srv=stack.enter_context(sp.Popen(cmd,cwd=tmp,stdout=sp.PIPE))
        stack.callback(srv.terminate)
        addr=srv.stdout.readline().decode().strip()
        assert addr.startswith('127.0.0.1:'),addr
        cmd=['taskset','-c',cores[1],'./base.probe',addr,str(c)]
        driver=stack.enter_context(sp.Popen(cmd,stdin=sp.PIPE,stdout=sp.PIPE))
        stack.callback(driver.terminate)
        for i in range(c):
            for blob in packets(case,i,p):
                driver.stdin.write(len(blob).to_bytes(4,'big')+blob)
        driver.stdin.flush()
        assert driver.stdout.readline()==b'ready\n'
        if case=='MON':
            sock=stack.enter_context(socket.create_connection(('127.0.0.1',int(addr.split(':')[1])),timeout=5))
            sock.sendall(frame('MONITOR'))
            assert sock.recv(5,socket.MSG_WAITALL)==b'+OK\r\n'
            threading.Thread(target=drain,args=(sock,),daemon=True).start()
            stack.callback(sock.shutdown,socket.SHUT_RDWR)
        def run(n):
            start=snapshot(srv.pid)[0]
            driver.stdin.write(f'{n}\n'.encode())
            driver.stdin.flush()
            tag,throughput,_,*tail=driver.stdout.readline().decode().split()
            end,*memory=snapshot(srv.pid)
            assert tag=='batch' and end>=start
            return [float(throughput)*p,(end-start)/(c*n*p),*map(float,tail),*memory]
        yield run


def measure():
    cpus=sorted(os.sched_getaffinity(0))
    print('CPU set',cpus)
    half=max(1,len(cpus)//2)
    pools=[','.join(map(str,v)) for v in (cpus[:half],cpus[half:])]
    assert all(pools)
    # Keep one-connection runs on separate physical cores. Retain the two
    # worker pools for multi-connection requests.
    topo=sp.check_output(['lscpu','-p=CPU,CORE'],text=True).splitlines()
    physical={}
    for line in topo:
        if line and not line.startswith('#'):
            cpu,core=map(int,line.split(','))
            if cpu in cpus:
                physical.setdefault(core,str(cpu))
    singles=list(physical.values())[:2] if len(physical)>1 else pools
    print('Client/server CPUs',singles,'pools',pools,flush=True)
    raw=open('results/pairs.jsonl','w',buffering=1)
    orders=list(itertools.permutations(('base','same','pr')))
    def record(name,rounds):
        assert all(len(r)==3 for r in rounds)
        cols=['ops_s','cpu_ns','p50_ns','p99_ns','p999_ns','anon_kib','file_kib','uss_kib']
        print(json.dumps(dict(name=name,columns=cols[:len(rounds[0]['base'])],rows=rounds)),file=raw)
        for other in ('pr','same'):
            a=list(zip(*(r['base'] for r in rounds)))
            b=list(zip(*(r[other] for r in rounds)))
            stats=[]
            for i,(x,y) in enumerate(zip(a,b)):
                delta=[100*(v/u-1) for u,v in zip(x,y) if u>0]
                if not delta:
                    stats.append('n/a')
                    continue
                bad=sum(d<0 if i==0 else d>0 for d in delta)
                stats.append(f'{median(delta):+.2f}({bad})')
            print('PAIR',name,other,len(rounds),*stats,flush=True)
            if other=='pr':
                print('LEVEL',name,*[f'{median(x):.2f}/{median(y):.2f}' for x,y in zip(a,b)],flush=True)
    print('Percent changes (adverse rounds): op/s CPU/op p50 p99 p99.9 anon file USS')
    for size,repeat in [(0,48),(64,12),(262144,24),(524288,24)]:
        results={}
        for i in range(repeat):
            for version in orders[i%6]:
                side='pr' if version=='pr' else 'base'
                cores=','.join(map(str,cpus)) if size else str(cpus[(i//6)%len(cpus)])
                cmd=['taskset','-c',cores,'./'+side+'.probe']+([str(size)] if size else [])
                output=sp.check_output(cmd,text=True)
                for line in output.splitlines():
                    name,*values=line.split()
                    assert len(values)==5
                    results.setdefault(name,[{} for _ in range(repeat)])[i][version]=list(map(float,values))
        assert len(results)==(4 if size else 28)
        for name,rows in results.items():
            record(('WAL/' if size else 'embedded/')+name,rows)
    cases=[('memory',w,p,1) for w in ['GET','SET','MIX','HSET','GET4K','SET4K','TRACK','HOT','MON','MSET','SINTER'] for p in (1,16)]
    cases+=[('memory',w,p,4) for w,p in [('GET',1),('SET',1),('MIX',16)]]
    cases+=[(mode,w,p,1) for mode in ('everysec','always') for w in ('SET','MIX') for p in (1,16)]
    shutil.copy2('base.server','same.server')
    for mode,w,p,c in cases:
        n={'memory':5200,'everysec':3000,'always':1000}[mode]
        rows=[]
        for rotation in range(6 if c == 4 else 2):
            with ExitStack() as stack:
                pins=singles if c==1 else pools
                runs={s:stack.enter_context(client(s,mode,w,p,c,pins[::1 if rotation%2==0 else -1])) for s in orders[(rotation*5)%6]}
                for run in runs.values():
                    run(min(500,n//4))
                for order in orders:
                    rows.append({s:runs[s](n) for s in order})
        record(f'{mode}/{w}/P{p}/C{c}',rows)
    raw.close()


if __name__=='__main__':
    if sys.argv[1]=='build':
        build(sys.argv[2])
    else:
        measure()
