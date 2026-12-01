from pathlib import Path
import fcntl,hashlib,json,random,subprocess,tempfile
from run import D,SITE,ROOT,BIN,CPUS,AUX,LOCK,env,throttle
cores=CPUS+list(range(AUX,AUX+8,2))
assert len(set(cores))==8
key='separate fused vector_calls batch_frames io_ns max_inflight'.split()
arms=[('plain',1),('plain',2),('plain',4),('vector',1),('vector',2),('dsync',1),('dsync',2)]
sha=hashlib.file_digest(BIN.open('rb'),'sha256').hexdigest()
with open(LOCK,'a') as lock,open(D/'coexist.jsonl','x') as out:
    for rep in range(3):
        for mode,lanes in random.Random(94107+SITE+rep).sample(arms,len(arms)):
            fcntl.flock(lock,fcntl.LOCK_EX)
            with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-8caller-') as p:
                argv=[BIN,'run','raw',p,str(lanes),'4096','192',','.join(map(str,cores)),str(AUX)]
                th=throttle()
                r=subprocess.run(argv,env=env(mode)|{'LD_PRELOAD':str(D/'probe.so')},text=True,capture_output=True,check=True,timeout=18)
                z=json.loads(r.stdout)
                th=throttle()-th
            fcntl.flock(lock,fcntl.LOCK_UN)
            lines=[x.split()[2:] for x in r.stderr.splitlines() if x.startswith('MECH ')]
            assert len(lines)==2,r.stderr
            s=[dict(zip(key,map(int,line),strict=True)) for line in lines]
            assert z['verified']==8 and z['frames']==1536+lanes
            for v in s:
                assert (v['separate']==0)==(mode=='dsync')
                assert (v['fused']==0)==(mode!='dsync')
                if mode!='plain':assert v['batch_frames']==1536
            out.write(json.dumps(z|dict(site=SITE,mode=mode,lanes=lanes,rep=rep,io=s,elf=sha,throttled=th))+'\n')
            out.flush()
            print('COEXIST',SITE,rep,mode,lanes,round(3072e9/(z['first']['wall']+z['second']['wall'])),flush=True)
print('COEXIST_DONE')
