from pathlib import Path
import fcntl,json,os,struct,subprocess,tempfile
from panel import BIN,D,ROOT,SITE,LOCK,args,env

CAP=65536
EDGE=4096+CAP
def fixture(arm,p,mode,extra=None):
    r=subprocess.run([BIN,mode,p],env=env(arm,CAP)|(extra or {}),text=True,capture_output=True,timeout=15)
    return r
def recover(arm,p):
    r=fixture(arm,p,'open')
    assert r.returncode==0,r.stderr
    return r.stdout.strip()
def generation(p):
    h=(p/'state.wal').read_bytes()[:24]
    assert h[:8]==b'NZSPLT01'
    return struct.unpack('<Q',h[16:24])[0]
def hook(which):return {'LD_PRELOAD':str(D/'fault.so'),'NAZO_BOUNDARY_FAULT':which}
def inject(p,offset,data):
    with p.open('r+b',buffering=0) as f:
        f.seek(offset);f.write(data);os.fdatasync(f.fileno())

with open(LOCK,'a') as l,open(D/'faults.jsonl','x') as out:
    fcntl.flock(l,fcntl.LOCK_EX)
    def emit(r):
        out.write(json.dumps(r|dict(site=SITE))+'\n')
        out.flush()

    for arm in ('filled','sparse'):
        for fault in ('data-short','ledger-short','before-sync-eio','after-sync-eio','after-sync-kill'):
            with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-boundary-fault-') as scratch:
                p=Path(scratch)
                assert fixture(arm,p,'atomic-seed').stdout.strip()=='ack 1'
                assert (p/'state.wal').stat().st_size==EDGE+20
                r=fixture(arm,p,'atomic-update',hook(fault))
                assert r.returncode and 'ack 2' not in r.stdout,(r,fault)
                if fault.endswith('kill'):assert r.returncode==-9,(fault,r)
                else:assert 'Input/output error' in r.stderr,(fault,r.stderr)
                before=(p/'state.wal').stat().st_size
                seen=recover(arm,p)
                after=(p/'state.wal').stat().st_size
                if fault in ('data-short','ledger-short'):
                    assert seen=='Some(1) Some(1)' and after==EDGE+20,(fault,seen,after)
                elif fault.startswith('after-sync'):assert seen=='Some(2) Some(2)',seen
                else:assert seen in ('Some(1) Some(1)','Some(2) Some(2)'),seen
                assert fixture(arm,p,'atomic-update').returncode==0
                assert recover(arm,p)=='Some(2) Some(2)'
                emit(dict(arm=arm,case=fault,before=before,after=after,seen=seen))

        for fault in ('before-reuse-exchange','after-reuse-exchange','reuse-dir-eio','after-reuse-dir-sync'):
            with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-boundary-gens-') as scratch:
                p=Path(scratch)
                r=subprocess.run(args('panel',p,(1,64,100,0),1234),env=env(arm,CAP)|hook(fault),
                    timeout=20,text=True,capture_output=True)
                if fault.endswith('eio'):assert 'Input/output error' in r.stderr,r.stderr
                else:assert r.returncode==-9,(fault,r)
                g=generation(p)
                assert g==(2 if fault=='before-reuse-exchange' else 3),(fault,g)
                assert recover(arm,p)=='Some(0) Some(1)'
                # Reopen (thus stabilize the directory), reclaim and reopen
                # again without retrying the interrupted checkpoint.
                follow=subprocess.run(args('panel',p,(1,64,100,0),1234),env=env(arm,CAP),
                    timeout=20,text=True,capture_output=True,check=True)
                z=json.loads(follow.stdout)
                assert z['verified']==256 and generation(p)==g+2
                emit(dict(arm=arm,case=fault,generation=g,after=g+2,seen='Some(0) Some(1)'))

        for section in ('payload','ledger','header'):
            with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-boundary-corrupt-') as scratch:
                p=Path(scratch)
                assert fixture(arm,p,'atomic-seed').stdout.strip()=='ack 1'
                at={'payload':4096+21,'ledger':EDGE+16,'header':24}[section]
                wal=p/'state.wal'
                byte=wal.read_bytes()[at]
                inject(wal,at,bytes([byte^1]))
                state=wal.read_bytes()
                seen=recover(arm,p)
                assert seen.startswith('InvalidData:') and state==wal.read_bytes()
                emit(dict(arm=arm,case='corrupt-'+section,seen=seen))
print('FAULT_DONE')
