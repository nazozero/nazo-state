from pathlib import Path
import fcntl,hashlib,json,os,random,subprocess,sys,tempfile

D=Path(__file__).resolve().parent
SITE=int(sys.argv[1])
ROOT=Path(sys.argv[2])
BIN=D/'target/release/nazo-split-eof'
CPUS,AUX=([362,364,366,368],361) if SITE==1 else ([254,256,258,260],253)
LOCK='/tmp/nazo-state-round5-timing.lock'
MOUNT=subprocess.check_output(['findmnt','-T',str(ROOT),'-n','-o','FSTYPE,MAJ:MIN'],text=True).split()
CASES=[(1,64,100,512),(4,64,100,1024),(1,4096,100,512),(4,4096,100,1024),
       (4,64,50,2048),(4,4096,20,3072),(4,4096,50,2048)]
ARMS=('inline','sparse','filled')

def env(arm,capacity):
    return os.environ|{'NAZO_BOUNDARY_LAYOUT':arm,'NAZO_BOUNDARY_CAPACITY':str(capacity)}

def args(stage,path,case,seed):
    callers,size,writes,ops=case
    return [BIN,stage,path,str(ops),str(size),str(writes),str(seed),','.join(map(str,CPUS[:callers])),str(AUX)]

def throttled():
    p=Path('/sys/fs/cgroup/cpu/cpu.stat')
    return int(dict(l.split() for l in p.read_text().splitlines())['nr_throttled'])

def signature(r):
    return r['frames'],r['oracle'],[(w['ops'],w['writes'],w['oracle']) for w in r['windows']]

def run(lock,arm,case,rep):
    cap=128*1024 if case[1]==64 else 8*1024*1024
    fcntl.flock(lock,fcntl.LOCK_EX)
    with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-boundary-panel-') as db:
        t=throttled()
        p=subprocess.run(args('panel',db,case,0x74001+rep),env=env(arm,cap),check=True,capture_output=True,text=True,timeout=35)
        r=json.loads(p.stdout)
        r['throttled']=throttled()-t
    fcntl.flock(lock,fcntl.LOCK_UN)
    assert r['errors']==0 and r['verified']==256
    if arm!='inline':
        assert r['external_frames']==r['frames']
        assert r['rotations'][0]['after']['generation']==2 and r['rotations'][1]['after']['generation']==3
        assert r['rotations'][0]['after']['spare']==r['after_seed']['inode']==r['rotations'][1]['after']['inode']
        assert r['rotations'][1]['after']['spare']==r['rotations'][0]['after']['inode']
    return r|dict(arm=arm,site=SITE,mount=MOUNT,rep=rep,case=case,capacity=cap,elf=ELF)

if __name__=='__main__':
    ELF=hashlib.file_digest(BIN.open('rb'),'sha256').hexdigest()
    with open(LOCK,'a') as lock,open(D/'panel.jsonl','x') as out:
        for rep in range(3):
            for case in random.Random(50174+rep).sample(CASES,len(CASES)):
                i=(CASES.index(case)+rep+SITE)%3
                run_order=ARMS[i:]+ARMS[:i]
                rows=[run(lock,arm,case,rep) for arm in run_order]
                assert all(signature(r)==signature(rows[0]) for r in rows)
                for r in rows:
                    out.write(json.dumps(r,separators=(',',':'))+'\n')
                out.flush()
                print('RUN',SITE,case,rep,[(r['arm'],round(3*case[3]*1e9/sum(w['wall_ns'] for w in r['windows']))) for r in rows],flush=True)
    print('PANEL_DONE',SITE)
