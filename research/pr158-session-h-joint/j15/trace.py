"""Attribute whole short bursts on the actual, unmodified release ELF. No timing."""
import json,sys,os,subprocess as sp,socket,struct,contextlib,collections,tempfile
from pathlib import Path
def command(*args):
    return b'*%d\r\n'%len(args)+b''.join(b'$%d\r\n'%len(a)+a+b'\r\n' for a in args)
K=[b'h-proof:%08d'%i for i in range(4)]
def verify(sock,req,expected,n):
    sock.sendall(req*n)
    buf=bytearray()
    goal=expected*n
    while len(buf)<len(goal):
        part=sock.recv(len(goal)-len(buf))
        assert part
        buf+=part
    assert buf==goal
def capture(arm,binary):
    val=b'a'*64
    hit=b'$64\r\n'+val+b'\r\n'
    with tempfile.TemporaryFile() as f:
        f.truncate(131072)
        env=dict(os.environ,LD_PRELOAD=str(Path('libframes.so').resolve()),H_PROFILE_FD=str(f.fileno()))
        with sp.Popen(['taskset','-c','168',binary,'127.0.0.1:0','128'],env=env,pass_fds=(f.fileno(),),stdout=sp.PIPE,text=True) as p:
          try:
            addr=p.stdout.readline().strip()
            assert addr.startswith('127.0.0.1:'),addr
            with socket.create_connection(('127.0.0.1',int(addr.split(':')[1])),timeout=10) as sock:
                regions=[line.split() for line in Path(f'/proc/{p.pid}/maps').read_text().splitlines()
                         if line.endswith('/nazo-state-server') and 'r-xp' in line]
                assert len(regions)==1,regions
                lo,hi=[int(k,16) for k in regions[0][0].split('-')]
                loads=[s.split() for s in sp.check_output(['readelf','-lW',str(binary)],text=True).splitlines() if 'LOAD ' in s and ' R E ' in s]
                assert len(loads)==1
                offset,virtual=[int(x,16) for x in loads[0][1:3]]
                assert virtual>=offset and virtual%4096==offset%4096
                bias=lo-int(regions[0][2],16)-(virtual-offset)
                for k in K:verify(sock,command(b'SET',k,val),b'+OK\r\n',1)
                for name,args,reply in [('ping',[b'PING'],b'+PONG\r\n'),('get',[b'GET',K[0]],hit),('miss',[b'GET',b'absent'],b'$-1\r\n'),('set',[b'SET',K[0],val],b'+OK\r\n'),('mget',[b'MGET',*K],b'*4\r\n'+4*hit),('exists',[b'EXISTS',*K],b':4\r\n')]:
                    req=command(*args)
                    verify(sock,req,reply,16)
                    os.pwrite(f.fileno(),bytes(131072),0)
                    os.pwrite(f.fileno(),struct.pack('Q',1),0)
                    verify(sock,req,reply,16)
                    os.pwrite(f.fileno(),bytes(8),0)
                    # Receipt can race a worker finishing a post-send clock.
                    # Retire the previous turn before reading its last row.
                    verify(sock,command(b'PING'),b'+PONG\r\n',1)
                    data=os.pread(f.fileno(),131072,0)
                    total=struct.unpack_from('Q',data,8)[0]
                    assert total<500
                    hist=collections.Counter()
                    for j in range(total):
                        event,n,*addrs=struct.unpack_from('32Q',data,16+256*j)
                        assert n and n<=30,(arm,name,total,j,event,n)
                        hist[(event,tuple(hex(x-bias-1) for x in addrs[:n] if lo<=x<hi)[:7])]+=1
                    yield dict(arm=arm,op=name,n=16,events=total,paths=[[i,ct,stack] for (i,stack),ct in hist.most_common()])
          finally:p.terminate()
def emit(arm):
    binary=Path('../frame/tcp/bin',arm).resolve()
    rows=list(capture(arm,str(binary)))
    addrs=sorted({x for z in rows for _,_,st in z['paths'] for x in st})
    data=sp.check_output(['llvm-symbolizer','--inlining','--demangle','-e',str(binary),*addrs],text=True)
    blocks=data.strip().split('\n\n')
    assert len(blocks)==len(addrs),(len(addrs),len(blocks))
    lookup={}
    for addr,b in zip(addrs,blocks):
        labels=[ln.split('/src/')[-1] for ln in b.splitlines()[1::2] if '/src/' in ln and '/rustc/' not in ln]
        lookup[addr]=labels[:4] or [b.splitlines()[0][:85]]
    for r in rows: print(json.dumps(r,separators=(',',':')))
    print(json.dumps(dict(arm=arm,sources=lookup),separators=(',',':')))
for a in sys.argv[1:]:emit(a)
