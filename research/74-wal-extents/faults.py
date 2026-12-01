from pathlib import Path
import fcntl,hashlib,json,os,subprocess,tempfile
from panel import BIN, D, ROOT, SITE, LOCK

def invoke(mode,path,arm=0,fault=None,check=True):
    env=os.environ|{'NAZO_WAL_RESERVE_BYTES':str(arm)}
    if fault:
        env|={'LD_PRELOAD':str(D/'probe.so'),'NAZO_WAL_FAULT':fault}
    return subprocess.run([BIN,mode,path],env=env,check=check,capture_output=True,text=True,timeout=10)

def reconcile(path,arm):
    return invoke('open',path,arm).stdout.strip()

def format_witness(root):
    p=root/'witness'
    p.mkdir()
    assert invoke('atomic-seed',p).stdout.strip()=='ack 1'
    old=(p/'state.wal').read_bytes()
    assert invoke('atomic-update',p).stdout.strip()=='ack 2'
    full=(p/'state.wal').read_bytes()
    cut=len(old)+20+11
    a=full[:cut]+bytes(len(full)-cut)
    b=full[:cut]
    assert a!=full and a.rstrip(b'\0')==b.rstrip(b'\0')
    q=root/'corrupt-complete'
    q.mkdir()
    (q/'state.wal').write_bytes(a)
    x=reconcile(q,0)
    assert x.startswith('InvalidData: journal frame checksum mismatch'),x
    assert (q/'state.wal').read_bytes()==a
    q=root/'incomplete'
    q.mkdir()
    (q/'state.wal').write_bytes(b)
    y=reconcile(q,0)
    assert y=='Some(1) Some(1)',y
    assert (q/'state.wal').read_bytes()==old
    pad=lambda v:v+bytes(4096-len(v))
    assert pad(a)==pad(b)
    oldgen=root/'old-generation'
    oldgen.mkdir()
    (oldgen/'state.wal').write_bytes(full)
    fd=os.open(oldgen/'state.wal',os.O_RDWR)
    os.pwrite(fd,old,0)
    os.fdatasync(fd)
    os.close(fd)
    z=reconcile(oldgen,0)
    assert z=='Some(2) Some(2)',z
    return dict(complete_corrupt=x,short_recovery=y,prefilled_equal_sha256=hashlib.sha256(pad(a)).hexdigest(),
        complete_length=len(a),partial_length=len(b),full_prefill_length=4096,unretired_stale_generation=z,durable_new_prefix='Some(1) Some(1)')

with open(LOCK,'a') as l,open(D/'faults.jsonl','x') as out:
    fcntl.flock(l,fcntl.LOCK_EX)
    with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-wal-witness-') as d:
        out.write(json.dumps(format_witness(Path(d))|dict(site=SITE))+'\n')
    for arm in (0,256*1024):
        for m in ('short-header','short-payload','pre-sync-eio','post-sync-eio','post-sync-kill'):
            with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-wal-eio-') as d:
                assert invoke('atomic-seed',d,arm).stdout.strip()=='ack 1'
                before=(Path(d)/'state.wal').stat().st_size
                r=invoke('atomic-update',d,arm,m,False)
                assert 'ack 2' not in r.stdout
                assert r.returncode!=0
                if m.endswith('kill'):
                    assert r.returncode==-9
                else:
                    assert 'Input/output error' in r.stderr,r.stderr
                after=(Path(d)/'state.wal').stat().st_size
                recovered=reconcile(d,arm)
                if m.startswith('short'):
                    assert recovered=='Some(1) Some(1)' and (Path(d)/'state.wal').stat().st_size==before
                elif m.startswith('post-sync'):
                    assert recovered=='Some(2) Some(2)'
                else:
                    assert recovered in ('Some(1) Some(1)','Some(2) Some(2)')
                out.write(json.dumps(dict(site=SITE,reservation=arm,fault=m,returncode=r.returncode,ack1=True,
                    ack2=False,before=before,after=after,recovered=recovered))+'\n')
                out.flush()
print('FAULTS_DONE',SITE)
