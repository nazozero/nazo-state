"""Single-binary #153 native TCP + normal/full/driver WAL, including cross-session recovery."""
import os,platform,random,sys,tempfile
from pathlib import Path
import compare as c
from compare import run
BASE=os.environ.get('NAZO_FILE_BASE','438ce30df0bc21c97ef13f4be264105cf7bdd121')
def reply(f):
    line=f.readline()
    assert line.endswith(b'\r\n'),line
    tag,body=line[:1],line[1:-2]
    if tag==b'+':return body
    if tag==b':':return int(body)
    if tag==b'$':
        n=int(body)
        if n==-1:return None
        value=f.read(n);assert len(value)==n and f.read(2)==b'\r\n'
        return value
    if tag==b'_':assert not body;return None
    if tag==b'*':return [reply(f) for _ in range(int(body))]
    if tag==b'%':return {reply(f):reply(f) for _ in range(int(body))}
    raise AssertionError(line)
def smoke(binary,arm,path,mode):
    key=b'\xffprobe\x00'
    def send(sock,*args):sock.sendall(run.frame(*args))
    for phase in ('write','recover'):
        with run.launch(binary,arm,mode,path) as (port,_),run.connect(port) as sock,run.connect(port) as peer,sock.makefile('rb') as f,peer.makefile('rb') as p:
            send(sock,b'HELLO',b'3')
            hello=reply(f);assert len(hello)==7 and hello[b'proto']==3 and hello[b'server']==b'nazo-state'
            send(sock,b'SELECT',b'18446744073709551615');assert reply(f)==b'OK'
            if phase=='write':
                send(peer,b'GET',key);assert reply(p) is None
                send(sock,b'GET',key);assert reply(f) is None
                send(peer,b'SET',key,b'flat');assert reply(p)==b'OK'
                send(sock,b'HSET',key,b'field',b'\xffvalue\x00');assert reply(f)==1
            send(peer,b'GET',key);assert reply(p)==b'flat'
            send(sock,b'HGET',key,b'field');assert reply(f)==b'\xffvalue\x00'
    run.record(version=arm,mode=mode,protocol='RESP3 HELLO, sparse SELECT, RESP2 default, binary HSET/HGET, SIGKILL reopen',passed=True)
def main(up):
    c.BASE=BASE
    assert c.git(up,'rev-parse','HEAD')==c.COMPIO
    assert not c.git(up,'status','--porcelain','--untracked-files=no')
    run.record(base=BASE,compio=c.COMPIO,host=platform.platform(),study='native TCP matched WAL')
    arms=[('native-A','native'),('native-B','native'),('owner-native','owner-native'),('full','full'),('driver','driver')]
    with tempfile.TemporaryDirectory() as temp:
        tmp=Path(temp)
        binary=c.build(tmp,up,'file153',wal=True,replay=True)
        tree=tmp/'src-file153'
        if BASE=='14de192ec8b928d2766b1e342141b2c1334be474':
            import subprocess
            subprocess.run([sys.executable,str(c.HERE/'recovery/current/qual.py'),str(tree),str(tmp/'build'),str(run.OUT/'replay-current.jsonl')],check=True)
        assert c.git(tree,'diff','--exit-code',BASE,'--','src/lib.rs')==''
        assert '#![forbid(unsafe_code)]' in (tree/'src/lib.rs').read_text()
        assert 'unsafe' not in (tree/'src/compio_wal_study.rs').read_text()
        run.record(exe=c.digest(binary),arms=[v for v,_ in arms],root_forbid_unsafe=True)
        for arm,backend in arms:
            if arm=='native-B':continue
            with c.env(NAZO_FILE_IO=backend,NAZO_REPLAY_IO=backend if backend in ('full','driver') else 'stock'):
                for mode in ('write','sync'):
                    with c.env(NAZO_REPLAY_TRACE='1'),tempfile.TemporaryDirectory(dir=tmp) as state:smoke(binary,arm,Path(state)/'state',mode)
        for name in ('full','driver'):
            evidence=(run.OUT/(name+'-service.log')).read_text(errors='replace').splitlines()
            assert any(line.startswith('file-owner '+name+' ') for line in evidence)
            scans=[line for line in evidence if line.startswith('SCAN '+name+'-')]
            assert scans, f'{name} did not submit recovery reads'
            run.record(version=name,actual_replay=scans[-1])
        rng=random.Random(1532026)
        for block in range(6):
            if block%2==0:
                order=[(arm,backend,mode) for arm,backend in arms for mode in ('write','sync')]
                rng.shuffle(order)
            else:order.reverse()
            for arm,backend,mode in order:
                with c.env(NAZO_FILE_IO=backend,NAZO_REPLAY_IO=backend if backend in ('full','driver') else 'stock'),tempfile.TemporaryDirectory(dir=tmp) as state:
                    c.durable(binary,arm,Path(state),mode,16,block)
if __name__=='__main__':main(Path(sys.argv[1]).resolve())
