"""Exercise only the supported 64-bit Linux service with V's non-minimal length fixtures."""
from pathlib import Path
import tempfile,json,hashlib
from services import cmd,serving,image,put
exe='/platform24011/target/release/nazo-state-server'
for count in (0,1):
    for width,valid in ((1,True),(5,True),(6,True),(10,True),(11,False)):
        prefix=bytes([count]) if width==1 else bytes([128+count])+b'\x80'*(width-2)+b'\0'
        data=image(prefix+(put(b'k',b'v') if count else b''))
        if width==6:assert data==Path(f'/review/tests/count{count}.wal').read_bytes()
        for mode in ('write','sync'):
            with tempfile.TemporaryDirectory() as tmp:
                wal=Path(tmp)/'state.wal';wal.write_bytes(data)
                with serving(exe,tmp,mode) as (f,error):
                    assert (f is not None)==valid and (valid or 'InvalidData' in error)
                    result=cmd(f,b'GET',b'k') if valid else None
                    assert result==(b'v' if valid and count else None)
                assert wal.read_bytes()==data
                print(json.dumps(dict(mode=mode,count=count,width=width,accepted=valid,value=result.decode() if result else None,error=error,sha256=hashlib.sha256(data).hexdigest())))
