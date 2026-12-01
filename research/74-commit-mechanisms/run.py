from pathlib import Path
import fcntl,hashlib,json,os,random,subprocess,sys,tempfile
D=Path(__file__).resolve().parent
SITE=int(sys.argv[1]); ROOT=Path(sys.argv[2])
BIN=D/'target/release/nazo-commit-mechanisms'
MOUNT=subprocess.check_output(['findmnt','-T',str(ROOT),'-n','-o','FSTYPE,MAJ:MIN'],text=True).split()
CPUS,AUX=([362,364,366,368],361) if SITE==1 else ([254,256,258,260],253)
LOCK='/tmp/nazo-state-round5-timing.lock'
def cmd(p,kind='raw',method='run',lanes=1,size=4096,ops=384,workers=4):
    return [BIN,method,kind,p,str(lanes),str(size),str(ops),','.join(map(str,CPUS[:workers])),str(AUX)]
def env(mode):
    return os.environ|{'NAZO_MECHANISM':mode}
def throttle():
    return int(dict(l.split() for l in Path('/sys/fs/cgroup/cpu/cpu.stat').read_text().splitlines())['nr_throttled'])
def run():
    elf=hashlib.file_digest(BIN.open('rb'),'sha256').hexdigest()
    # The stock engines anchor only the chosen four-key 4 KiB cell. Raw
    # arms carry serialized payload and do not implement a key/value engine.
    cases=[('raw',m,l,4096) for m in ('plain','vector','dsync') for l in (1,2,4)]
    cases += [('raw',m,l,64) for m in ('vector','dsync') for l in (1,2)]
    cases += [('af3','stock',1,4096),('kevy','stock',1,4096)]
    with open(LOCK,'a') as lock,open(D/'panel.jsonl','x') as out:
        for rep in range(3):
            for kind,mode,lanes,size in random.Random(0x7410+rep+SITE).sample(cases,len(cases)):
                fcntl.flock(lock,fcntl.LOCK_EX)
                with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-mechanism-panel-') as temp:
                    t=throttle()
                    r=subprocess.run(cmd(temp,kind,lanes=lanes,size=size),env=env('plain' if mode=='stock' else mode),
                        text=True,capture_output=True,timeout=30,check=False)
                    if r.returncode:raise RuntimeError((kind,mode,lanes,size,r.stderr))
                    z=json.loads(r.stdout)
                    z['throttled']=throttle()-t
                fcntl.flock(lock,fcntl.LOCK_UN)
                assert z['verified']==4 and z['first']['n']==z['second']['n']==1536
                if kind=='raw':assert z['frames']==1536+lanes
                out.write(json.dumps(z|dict(site=SITE,mount=MOUNT,elf=elf,kind=kind,mode=mode,lanes=lanes,size=size,rep=rep),
                    separators=(',',':'))+'\n')
                out.flush()
                print('RECORD',SITE,rep,kind,mode,lanes,size,round(3072e9/(z['first']['wall']+z['second']['wall'])),flush=True)
    print('PANEL_DONE',SITE)
if __name__=='__main__':run()
