"""Produce two small noncanonical Postcard sequence-length fixtures and observe each service mode."""
from pathlib import Path
import json,hashlib,sys,tempfile
from services import image,put,serving,cmd
for count in (0,1):
    data=image(bytes([128+count])+b'\x80'*4+b'\0'+(put(b'k',b'v') if count else b''))
    name=f'count{count}.wal'
    Path(name).write_bytes(data)
    for label,exe in (x.split('=',1) for x in sys.argv[1:]):
        for mode in ('sync','write'):
            with tempfile.TemporaryDirectory() as tmp:
                wal=Path(tmp)/'state.wal';wal.write_bytes(data)
                with serving(exe,tmp,mode) as (f,error):
                    value=cmd(f,b'GET',b'k') if f else None
                    print(json.dumps(dict(file=name,engine=label,mode=mode,open=f is not None,error=error,get=value.decode() if value else None,sha256=hashlib.sha256(data).hexdigest())),flush=True)
                assert wal.read_bytes()==data

