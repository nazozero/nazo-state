"""Offline WAL conformance through actual loopback services. Run in an isolated Linux directory."""
import binascii, contextlib, hashlib, json, os, pathlib, select, socket, struct, subprocess, sys, tempfile, time
from pathlib import Path
def vu(n):
    out=bytearray()
    while n>=128:out.append(128|(n&127));n>>=7
    out.append(n);return bytes(out)
def buf(s):return vu(len(s))+s
def put(k,v,expiry=None):
    date=b'\0' if expiry is None else b'\1'+vu(expiry//10**9)+vu(expiry%10**9)
    return b'\0'+buf(k)+buf(v)+date
def frame(p):return struct.pack('<QQI',len(p),((1<<64)-1)^len(p),binascii.crc32(p))+p
def image(*parts):return b'NZSTATE1'+b''.join(frame(p) for p in parts)
def cmd(f,*args):
    f.write(b'*'+str(len(args)).encode()+b'\r\n'+b''.join(b'$'+str(len(s)).encode()+b'\r\n'+s+b'\r\n' for s in args))
    line=f.readline().rstrip(b'\r\n')
    if line[:1]==b'$':
        n=int(line[1:])
        if n<0:return None
        data=f.read(n);assert f.read(2)==b'\r\n';return data
    return line
@contextlib.contextmanager
def serving(exe,folder,mode):
    p=subprocess.Popen([exe,'127.0.0.1:0','2',folder,mode],stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    try:
        assert select.select([p.stdout],[],[],10)[0],"open timeout"
        addr=p.stdout.readline().decode().strip()
        if not addr:
            code=p.wait(timeout=5);assert code!=0
            yield None,p.stderr.read().decode().strip()
        else:
            with socket.create_connection(('127.0.0.1',int(addr.rsplit(':',1)[1])),3) as s:
                with s.makefile('rwb',buffering=0) as f:yield f,None
    finally:
        if p.poll() is None:p.terminate()
        p.wait(timeout=5);p.stdout.close();p.stderr.close()
def row(**args):print(json.dumps(args,sort_keys=True),flush=True)
def cases():
    # Non-minimal but small numeric representations; same logical count in each pair.
    for count in (0,1):
        for width in (1,2,5,6,10,11):
            prefix=bytes([count]) if width==1 else bytes([128+count])+b'\x80'*(width-2)+b'\0'
            p=prefix+(put(b'k',b'v') if count else b'');yield f'count-{count}-{width}',image(p),None,False
    yield 'overlong-inner-length',image(b'\1\0\x81\x00k\x81\x00v\0'),None,False
    for offset in (-2,-1,0,1,2):
        padding=b'z'*(65536-9+offset)
        p=b'\3'+put(b'p',padding)+put(b'k',b'v')+put(b'q',b'b'*66000)
        yield f'window-{offset}',image(p),None,False
    prefix=image(b'\1'+put(b'k',b'initial'))
    final=frame(b'\2'+put(b'k',b'new')+put(b'q',b'new'))
    yield 'torn',prefix+final[:-1],len(prefix),False
    yield 'extra',prefix+frame(b'\1'+put(b'k',b'new')+b'\0'),None,False
    damaged=bytearray(frame(b'\0\xff'));damaged[16]^=1
    yield 'both-errors',prefix+damaged,None,False
    yield 'duplicate-expired-replacement',image(b'\4'+put(b'k',b'old')+b'\1'+buf(b'k')+put(b'k',b'new')+put(b'k',b'expired',1)),None,False

def run(label,exe):
    assert Path(exe).is_file()
    for name,wanted,cut,_ in cases():
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/'state.wal';path.write_bytes(wanted)
            with serving(exe,d,'write') as (f,err):
                got=None if f is None else cmd(f,b'GET',b'k')
                if name.startswith('window'):
                    assert got==b'v'
                if name=='torn':assert got==b'initial' and cmd(f,b'GET',b'q') is None
                if name=='duplicate-expired-replacement':assert f is not None and got is None
                if name=='both-errors':assert err and 'checksum' in err
                if name=='extra':assert err and 'InvalidData' in err
            assert path.read_bytes()==(wanted if cut is None else wanted[:cut])
            row(test=name,engine=label,status='reject' if err else 'open',error=err,value=got.decode() if got else None,wal_sha=hashlib.sha256(wanted).hexdigest())
    for mode in ['write','sync']:
        with tempfile.TemporaryDirectory() as d:
            with serving(exe,d,mode) as (f,_):
                assert cmd(f,b'SET',b'binary\0',b'\xff\0')==b'+OK'
                if mode=='write':assert cmd(f,b'NZSYNC')==b'+OK'
            with serving(exe,d,'sync' if mode=='write' else 'write') as (f,_):
                assert cmd(f,b'GET',b'binary\0')==b'\xff\0'
            row(test='service-ack-cross-policy',engine=label,mode=mode,status='ok')
if __name__=='__main__':run(*sys.argv[1:])

