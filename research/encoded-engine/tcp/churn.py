"""Verify deterministic RESP mutations, post-checkpoint WAL suffixes and process restart.
python churn.py SERVER_ELF EXT4_SCRATCH OUT.csv [ROUNDS]"""
import csv, hashlib, random, socket, subprocess, sys, tempfile, time
from pathlib import Path
from contextlib import contextmanager
def frame(parts):
    return f'*{len(parts)}\r\n'.encode()+b''.join(f'${len(p)}\r\n'.encode()+p+b'\r\n' for p in parts)
def reply(f):
    line=f.readline()
    if not line.endswith(b'\r\n'): raise RuntimeError('incomplete reply')
    if line.startswith(b'+'):return line[1:-2]
    if line.startswith(b':'):return int(line[1:-2])
    if line.startswith(b'$'):
        n=int(line[1:-2])
        if n==-1:return None
        data=f.read(n)
        assert len(data)==n and f.read(2)==b'\r\n'
        return data
    if line.startswith(b'*'):return [reply(f) for _ in range(int(line[1:-2]))]
    raise RuntimeError(line)

def take(sock,f,batch):
    sock.sendall(b''.join(frame(parts) for parts,expected in batch))
    for command,expected in batch:
        actual=reply(f)
        if actual!=expected:
            raise AssertionError((command[0],command[1][:40] if len(command)>1 else '',type(expected),type(actual)))
@contextmanager
def service(binary,directory,mode):
    cmd=[str(binary),'127.0.0.1:0','4']
    if mode!='memory': cmd.extend([str(directory),mode])
    proc=subprocess.Popen(cmd,stdout=subprocess.PIPE,text=True)
    try:
        host,port=proc.stdout.readline().strip().rsplit(':',1)
        with socket.create_connection((host,int(port)),timeout=30) as sock, sock.makefile('rb') as reader:
            yield proc,sock,reader
    finally:
        proc.kill();proc.wait(timeout=10)

def metric(pid,file,field):
    return int(next(l for l in Path(f'/proc/{pid}/{file}').read_text().splitlines() if l.startswith(field)).split()[1])
def verify(sock,reader,keys,model):
    for start in range(0,len(keys),32):
        batch=keys[start:start+32]
        take(sock,reader,[([b'MGET',*batch],[model[k][0] if k in model else None for k in batch])])
    sock.sendall(b''.join(frame([b'PTTL',k]) for k in keys))
    for key in keys:
        ttl=reply(reader)
        expected=model.get(key)
        if expected is None: assert ttl==-2
        elif not expected[1]: assert ttl==-1
        else: assert 0 < ttl <= 3600000
def step(rng,keys,model):
    k=rng.choice(keys); other=rng.choice(keys); prev=model.get(k,(None,False))[0]
    val=rng.randbytes(rng.choice([0,1,4,8,16,17,32,64,65,96,127,128,512,4096,16384]))
    op=rng.randrange(12)
    if op==0:
        model[k]=(val,False);return [b'SET',k,val],b'OK'
    if op==1:
        if prev is None:model[k]=(val,False)
        return [b'SET',k,val,b'NX'],b'OK' if prev is None else None
    if op==2:
        if prev is not None:model[k]=(val,False)
        return [b'SET',k,val,b'XX'],b'OK' if prev is not None else None
    if op==3:
        model.pop(k,None);return [b'GETDEL',k],prev
    if op==4:return [b'GET',k],prev
    if op==5:
        model[k]=(val,True);return [b'PSETEX',k,b'3600000',val],b'OK'
    if op==6:
        count=sum(model.pop(x,None) is not None for x in {k,other})
        return [b'DEL',k,other,k],count
    if op==7:
        was=model.get(k,(None,False))[1]
        if prev is not None:model[k]=(prev,False)
        return [b'PERSIST',k],int(was)
    if op==8:
        model.pop(k,None);return [b'PEXPIRE',k,b'0'],int(prev is not None)
    if op==9:
        model[k]=(val,False)
        return [b'GETSET',k,val],prev
    if op==10:
        model[k]=(b'ignored',False);model[other]=(b'other',False);model[k]=(val,False)
        return [b'MSET',k,b'ignored',other,b'other',k,val],b'OK'
    return [b'MGET',k,other,k],[model.get(x,(None,False))[0] for x in (k,other,k)]

if __name__ == '__main__':
    binary=Path(sys.argv[1]).resolve()
    scratch=Path(sys.argv[2]).resolve()
    output=Path(sys.argv[3])
    rounds=int(sys.argv[4]) if len(sys.argv)>4 else 12
    digest=hashlib.sha256(binary.read_bytes()).hexdigest()
    with open(output,'w') as receipt:
        out=csv.writer(receipt)
        out.writerow(['elf_sha256','mode','round','pid','commands','keys','live','live_bytes','pss_kib','rss_high_kib','fds','threads','reopened_verified','epoch_elapsed_ns'])
        for mode in ('memory','write','sync'):
            with tempfile.TemporaryDirectory(dir=scratch) as temp:
                path=Path(temp)/'db'; model={}
                rng=random.Random(376452)
                keys=[i.to_bytes(2,'big')+b'q'*(i%41) for i in range(256)]
                per_process=rounds if mode=='memory' else 8
                for start in range(0,rounds,per_process):
                    with service(binary,path,mode) as (proc,sock,f):
                        verify(sock,f,keys,model)
                        for rnd in range(start,min(rounds,start+per_process)):
                            before=time.perf_counter_ns()
                            for block in range(16):
                                take(sock,f,[step(rng,keys,model) for _ in range(64)])
                            if mode!='memory':
                                take(sock,f,[([b'NZSYNC'],b'OK'),([b'NZCHECKPOINT'],b'OK')])
                            # Leave an acknowledged suffix after the checkpoint.
                            take(sock,f,[step(rng,keys,model) for _ in range(64)])
                            verify(sock,f,keys,model)
                            out.writerow([digest,mode,rnd,proc.pid,1088,len(keys),len(model),sum(len(v) for v,d in model.values()),
                                metric(proc.pid,'smaps_rollup','Pss:'),metric(proc.pid,'status','VmHWM:'),
                                len(list(Path(f'/proc/{proc.pid}/fd').iterdir())),len(list(Path(f'/proc/{proc.pid}/task').iterdir())),
                                int(mode!='memory' and rnd==start and start>0),time.perf_counter_ns()-before])
                            receipt.flush()
                if mode!='memory':
                    with service(binary,path,mode) as (p,s,f):verify(s,f,keys,model)
