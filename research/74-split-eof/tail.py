from pathlib import Path
import fcntl,hashlib,json,subprocess,tempfile
from panel import CPUS,AUX,D,LOCK,ROOT,SITE,env
exe=D/'target/release/tail'
sha=hashlib.file_digest(exe.open('rb'),'sha256').hexdigest()
with open(LOCK,'a') as lock,open(D/'tail.jsonl','x') as out:
    shape=None
    for arm in (('inline','filled') if SITE==1 else ('filled','inline')):
        fcntl.flock(lock,fcntl.LOCK_EX)
        with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-boundary-tail-') as p:
            r=subprocess.check_output([exe,p,','.join(map(str,CPUS)),str(AUX)],env=env(arm,8*1024*1024),text=True,timeout=150)
        fcntl.flock(lock,fcntl.LOCK_UN)
        row=json.loads(r)
        assert row['all']['n']==102400 and row['verified']==256
        order=(row['oracle'],row['writes']['n'],row['reads']['n'])
        if shape is None:shape=order
        assert shape==order
        out.write(json.dumps(row|dict(arm=arm,site=SITE,elf=sha))+'\n');out.flush()
        print('TAIL',SITE,arm,row['all'],flush=True)
print('TAIL_DONE')
