from pathlib import Path
import fcntl,json,os,struct,subprocess,tempfile,zlib
from panel import BIN, D, ROOT, SITE, LOCK, command

def frames(path):
    s=path.read_bytes()
    assert s[:8]==b'NZSTATE1'
    i=8
    n=0
    while i<len(s):
        length,inv,crc=struct.unpack_from('<QQI',s,i)
        assert length^inv==(1<<64)-1
        i+=20
        assert zlib.crc32(s[i:i+length])==crc
        i+=length
        n+=1
    assert i==len(s)
    return n

with open(LOCK,'a') as l,open(D/'rotation.jsonl','x') as out:
    fcntl.flock(l,fcntl.LOCK_EX)
    for arm in (0,256*1024):
        for case in ('before-rename','after-rename','directory-eio','after-directory-sync','replacement-enospc'):
            if arm==0 and case=='replacement-enospc':continue
            with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-wal-rotate-') as temp:
                env=os.environ|{'NAZO_WAL_RESERVE_BYTES':str(arm)}
                hook={'NAZO_ROTATION_FAULT':case,'LD_PRELOAD':str(D/'rotation.so')}
                # Zero timed mutations; both sides of rotation encode the exact
                # same 256 committed key/value pairs in different frame shapes.
                r=subprocess.run(command('panel',temp,(1,64,100,0),1),env=env|hook,text=True,capture_output=True,timeout=10)
                expected=256 if case in ('before-rename','replacement-enospc') else 1
                if case=='replacement-enospc':assert 'No space left on device' in r.stderr,r.stderr
                elif case=='directory-eio':assert 'Input/output error' in r.stderr,r.stderr
                else:assert r.returncode==-9,(case,r)
                assert r.returncode!=0
                assert frames(Path(temp)/'state.wal')==expected
                answer=subprocess.check_output([BIN,'open',temp],env=env,text=True,timeout=10).strip()
                assert answer=='Some(0) Some(1)',answer
                out.write(json.dumps(dict(site=SITE,reservation=arm,scenario=case,rc=r.returncode,frames=expected,recovered=answer))+'\n')
                out.flush()
print('ROTATION_DONE',SITE)
