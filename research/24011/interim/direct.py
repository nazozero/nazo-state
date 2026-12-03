"""Author acceptance: V's actual minimum WALs plus independent outer count boundary inputs."""
import hashlib,json,sys,tempfile
from pathlib import Path
from services import cmd,serving,frame,put,image
prefix=image(b'\1'+put(b'old',b'ok'))
def z(l,n):
    return bytes([n]) if l==1 else bytes([128+n])+b'\x80'*(l-2)+b'\0'
def cases(bits):
    for n in (0,1):
        for width in (1,2,5,6,10,11):
            d=image(z(width,n)+(put(b'k',b'v') if n else b''))
            if width==6:assert d==Path(f'/review/tests/count{n}.wal').read_bytes()
            yield f'{width}-byte-{n}',d,width<=(bits+6)//7,n!=0,None
    # Terminal group above the maximum for its target width.
    for n,last in [(5,16),(10,2)]:
        yield f'overflow-{n}',image(b'\x80'*(n-1)+bytes([last])),False,False,None
    yield 'unterminated',image(b'\x80\x80'),False,False,None
    yield 'missing-operation',image(b'\1'),False,False,None
    yield 'trailing',image(b'\0\1'),False,False,None
    tail=frame(b'\1'+put(b'k',b'v'))
    yield 'physical-short',prefix+tail[:-1],True,False,prefix
    bad=bytearray(frame(b'\x80'*11));bad[16]^=1
    yield 'crc-first',prefix+bad,False,False,None
def run():
    for bits,target in [(32,'i686-unknown-linux-gnu'),(64,'x86_64-unknown-linux-gnu')]:
        for arm in ['base','old','fixed']:
            path=Path('/fix24011/target')/target/'release/nazo-state-server' if arm=='fixed' else Path('/review/target-'+{'base':'b','old':'c'}[arm])/('i686-unknown-linux-gnu' if bits==32 else '')/'release/nazo-state-server'
            for mode in ['write','sync']:
                for name,data,expect,has_k,trunc in cases(bits):
                    with tempfile.TemporaryDirectory() as d:
                        wal=Path(d)/'state.wal';wal.write_bytes(data)
                        with serving(path,d,mode) as (f,error):
                            ok=f is not None
                            if arm=='old' and bits==32 and name in ('6-byte-0','6-byte-1','10-byte-0','10-byte-1'):expect=True
                            assert expect==ok,(arm,bits,name,error)
                            value=cmd(f,b'GET',b'k') if ok else None
                            prior=cmd(f,b'GET',b'old') if ok else None
                            if ok:assert value==(b'v' if has_k else None) and prior==(b'ok' if trunc else None)
                            else:assert 'InvalidData' in error
                            if name=='crc-first':assert 'checksum' in error
                        assert wal.read_bytes()==(data if trunc is None else trunc)
                        print(json.dumps(dict(bits=bits,arm=arm,mode=mode,case=name,opened=ok,error=error,value=value.decode() if value else None,prior=prior.decode() if prior else None,wal=hashlib.sha256(wal.read_bytes()).hexdigest())))
                # Normal production writer and cross-mode reopen after explicit barrier and checkpoint.
                with tempfile.TemporaryDirectory() as d:
                    old=Path('/review/target-b')/('i686-unknown-linux-gnu' if bits==32 else '')/'release/nazo-state-server'
                    for writer,reader in ((old,path),(path,old)):
                        with serving(writer,d,mode) as (f,_):
                            assert cmd(f,b'SET',b'k',b'\0\xff')==b'+OK' and cmd(f,b'NZSYNC')==b'+OK'
                            assert cmd(f,b'NZCHECKPOINT')==b'+OK'
                        wal=Path(d)/'state.wal';before=wal.read_bytes()
                        with serving(reader,d,('sync' if mode=='write' else 'write')) as (f,_):assert cmd(f,b'GET',b'k')==b'\0\xff'
                        assert wal.read_bytes()==before
                        print(json.dumps(dict(bits=bits,arm=arm,mode=mode,case='normal-cross',writer=str(writer),reader=str(reader),ok=True)))
run()

