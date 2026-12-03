"""Observe the recovery read sizes of real ELFs; elapsed times are not used."""
import collections,hashlib,json,os,re,select,signal,socket,subprocess,sys,tempfile
from pathlib import Path
from services import cmd
base,server,previous,explicit,folder,out=map(Path,sys.argv[1:])
wal=folder/'state.wal'
def digest(p):
    with p.open('rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
identity=digest(wal)
expected='013ca6f6df61181b453b0a67fccafe098c1990b7c86d289029f21966e5e6a694'
assert identity==expected
def expected_value(i):return bytes((i*73+j*31)%256 for j in range(4096))
def run(name,exe,mode):
    trace=out/(name+'.strace')
    args=[str(exe),'127.0.0.1:0','2']
    if mode!='memory':args += [str(folder)]
    if mode in ('write','sync'):args.append(mode)
    if mode=='explicit':args=[str(exe),'large',str(folder)]
    with tempfile.TemporaryDirectory() as wd:
        p=subprocess.Popen(['strace','-qq','-f','-y','-s','0','-e',
                            'trace=read,openat,fdatasync,fsync','-o',str(trace),*args],
                           stdout=subprocess.PIPE,stderr=subprocess.PIPE,cwd=wd,start_new_session=True)
        try:
            if mode=='explicit':
                stdout,err=p.communicate(timeout=30)
                assert p.returncode==0 and stdout.split()[-1]==b'8192',(stdout,err)
            else:
                assert select.select([p.stdout],[],[],20)[0],name
                addr=p.stdout.readline().strip();assert addr, name
                with socket.create_connection(('127.0.0.1',int(addr.rsplit(b':',1)[1])),10) as s,s.makefile('rwb',buffering=0) as f:
                    if mode=='memory':
                        assert cmd(f,b'SET',b'k',b'value')==b'+OK' and cmd(f,b'GET',b'k')==b'value'
                    else:
                        for i in (0,8191):
                            key=((i*0x9e3779b97f4a7c15)%(1<<64)).to_bytes(8,'little')
                            assert cmd(f,b'GET',key)==expected_value(i)
        finally:
            if p.poll() is None:os.killpg(p.pid,signal.SIGTERM)
            p.wait(timeout=10)
        if mode=='memory':assert not list(Path(wd).iterdir())
    body=trace.read_text()
    reads=[(int(a),int(b)) for a,b in re.findall(r'read\(\d+<[^>]*?/state\.wal>,.*?, (\d+)\)\s+= (\d+)',body)]
    if mode=='memory':
        assert not reads and not re.search(r'state\.wal|checkpoint\.tmp|"/[^"]*/\.lock"|\b(?:fdata)?sync\(|\bfsync\(',body)
    else:assert sum(b for a,b in reads)==wal.stat().st_size
    assert digest(wal)==identity
    print(json.dumps(dict(label=name,elf=digest(exe),mode=mode,reads=len(reads),wal=identity if reads else None,
                          requested=dict(collections.Counter(a for a,b in reads)),returned=dict(collections.Counter(b for a,b in reads)),
                          file_bytes=sum(b for a,b in reads),verified=8192 if mode=='explicit' else 2 if reads else 1)),flush=True)
    return reads
reference=run('production-write',base,'write')
assert max(a for a,b in reference)>1024*1024
for mode in ('write','sync','directory-only'):
    assert run('service-'+mode,server,mode)==reference
stream=run('explicit',explicit,'explicit')
assert max(a for a,b in stream)<=65536 and len(stream)>2
assert run('prior-auto-write',previous,'write')==stream
run('memory',server,'memory')
