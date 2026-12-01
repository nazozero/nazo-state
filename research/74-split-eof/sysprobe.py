from pathlib import Path
import fcntl,json,subprocess,tempfile
from panel import BIN, D, LOCK, ROOT, SITE, args, env
keys=('write_calls','write_bytes','write_ns','pwrite_calls','pwrite_bytes','pwrite_ns','fdatasync','unused','sync_ns')
with open(LOCK,'a') as lock,open(D/'sysprobe.jsonl','x') as out:
    for rep in range(2):
        for arm in (('inline','sparse','filled') if rep==0 else ('filled','sparse','inline')):
            fcntl.flock(lock,fcntl.LOCK_EX)
            with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-boundary-sys-') as temp:
                case=(4,4096,100,512)
                r=subprocess.run(args('panel',temp,case,0x174),env=env(arm,4*1024*1024)|{'LD_PRELOAD':str(D/'sysprobe.so')},
                    text=True,capture_output=True,check=True,timeout=25)
                s=[x.split()[2:] for x in r.stderr.splitlines() if x.startswith('BOUNDARY_IO')]
                assert len(s)==3,r.stderr
                saved=json.loads(r.stdout)
                for i,v in enumerate(s):
                    z=dict(zip(keys,map(int,v),strict=True));del z['unused']
                    assert z['fdatasync'] and z['fdatasync']<=512,z
                    assert z['write_calls']==(512*2 if arm=='inline' else 512),z
                    assert z['pwrite_calls']==(0 if arm=='inline' else 512),z
                    out.write(json.dumps(z|dict(site=SITE,arm=arm,rep=rep,window=i,n=512,wall_ns=saved['windows'][i]['wall_ns']))+'\n')
                    out.flush()
            fcntl.flock(lock,fcntl.LOCK_UN)
print('SYSPROBE_DONE')
