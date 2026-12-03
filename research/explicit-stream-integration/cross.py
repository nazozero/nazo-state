"""Production and candidate exchange checkpoint plus WAL suffix through RESP."""
import hashlib,json,tempfile,time,sys
from pathlib import Path
from services import serving,cmd
p,c=map(Path,sys.argv[1:])
for label,a,b in [('production-to-candidate',p,c),('candidate-to-production',c,p)]:
    with tempfile.TemporaryDirectory() as tmp:
        path=Path(tmp)/'state.wal'
        key=b'\0\xff';v=b'\xff\0'
        expiry=int(time.time()*1000)+3600000
        with serving(a,tmp,'write') as (f,err):
            assert f and cmd(f,b'SET',key,v,b'PXAT',str(expiry).encode())==b'+OK'
            assert cmd(f,b'SET',b'removed',b'old')==b'+OK'
            assert cmd(f,b'NZCHECKPOINT')==b'+OK'
            assert cmd(f,b'DEL',b'removed')==b':1'
            assert cmd(f,b'SET',b'empty',b'')==b'+OK'
            assert cmd(f,b'NZSYNC')==b'+OK'
        old=path.read_bytes()
        with serving(b,tmp,'sync') as (f,err):
            assert f and cmd(f,b'GET',key)==v and cmd(f,b'GET',b'removed') is None
            assert cmd(f,b'GET',b'empty')==b''
            start=int(time.time()*1000)
            ttl=int(cmd(f,b'PTTL',key)[1:])
            end=int(time.time()*1000)
            assert expiry-end-2<=ttl<=expiry-start+2
        assert old==path.read_bytes()
        print(json.dumps(dict(direction=label,checkpoint_and_suffix=True,barrier=True,bytes=len(old),
                              wal_sha256=hashlib.sha256(old).hexdigest(),file_unchanged=True,
                              ttl_ms=ttl,absolute_ms=expiry,before_ms=start,after_ms=end)))
