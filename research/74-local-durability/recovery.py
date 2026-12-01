from pathlib import Path
import fcntl,json,os,random,subprocess,sys,tempfile
D=Path(__file__).resolve().parent
site=int(sys.argv[1]);root=Path(sys.argv[2])
os.sched_setaffinity(0,{361 if site==1 else 253})
with open('/tmp/nazo-state-round5-timing.lock','a') as l, open(D/'recovery.jsonl','x') as out:
    for rep in range(3):
        for n in (0,512,1696):
            for arm in random.Random(51015+rep+n).sample(('local4','af3'),2):
                fcntl.flock(l,fcntl.LOCK_EX)
                with tempfile.TemporaryDirectory(dir=root,prefix='nazo74-recovery-') as p:
                    r=json.loads(subprocess.check_output([D/'target/release/recovery74',arm,p,str(n)],text=True,timeout=20))
                fcntl.flock(l,fcntl.LOCK_UN)
                assert all(x['verified']==256 for x in r['rows'])
                out.write(json.dumps(r|{'site':site,'rep':rep})+'\n');out.flush()
print('RECOVERY_DONE',site)
