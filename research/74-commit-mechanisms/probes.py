from pathlib import Path
import fcntl,json,os,subprocess,tempfile
from run import SITE,ROOT,D,LOCK,cmd,env
KEYS='separate fused vector_calls batch_frames io_ns max_inflight'.split()
with open(LOCK,'a') as lock,open(D/'probe.jsonl','x') as out:
    for rep in range(2):
        for mode,lanes in (('plain',1),('plain',2),('plain',4),('vector',2),('dsync',2)):
            fcntl.flock(lock,fcntl.LOCK_EX)
            with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-io-count-') as p:
                r=subprocess.run(cmd(p,lanes=lanes,ops=256),env=env(mode)|{'LD_PRELOAD':str(D/'probe.so')},
                                 capture_output=True,text=True,check=True,timeout=30)
            fcntl.flock(lock,fcntl.LOCK_UN)
            lines=[s.split()[2:] for s in r.stderr.splitlines() if s.startswith('MECH ')]
            assert len(lines)==2,r.stderr
            z=json.loads(r.stdout)
            for i,line in enumerate(lines):
                q=dict(zip(KEYS,map(int,line),strict=True))
                assert (q['fused']==0)==(mode!='dsync')
                assert (q['separate']==0)==(mode=='dsync')
                if mode!='plain':assert q['batch_frames']==1024 and q['vector_calls']==q['separate']+q['fused']
                out.write(json.dumps(q|dict(site=SITE,mode=mode,lanes=lanes,rep=rep,window=i,n=1024,
                    wall=z['first' if i==0 else 'second']['wall']))+'\n')
                out.flush()
print('PROBE_DONE')
