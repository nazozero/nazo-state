from pathlib import Path
import fcntl,hashlib,json,os,random,subprocess,sys,tempfile

D=Path(__file__).resolve().parent
SITE=int(sys.argv[1])
ROOT=Path(sys.argv[2])
BIN=D/'target/release/nazo-wal-extents'
CPUS,AUX=([362,364,366,368],361) if SITE==1 else ([254,256,258,260],253)
LOCK='/tmp/nazo-state-round5-timing.lock'
MOUNT=subprocess.check_output(['findmnt','-T',str(ROOT),'-n','-o','FSTYPE,MAJ:MIN'],text=True).split()
ELF=hashlib.file_digest(BIN.open('rb'),'sha256').hexdigest()
CASES=[
    (1,64,100,768),(4,64,100,1536),
    (1,4096,100,768),(4,4096,100,1536),
    (1,4096,20,2048),(1,4096,50,2048),
    (4,64,20,4096),(4,64,50,4096),
    (4,4096,20,4096),(4,4096,50,4096),
]

def throttled():
    p=Path('/sys/fs/cgroup/cpu/cpu.stat')
    return int(dict(l.split() for l in p.read_text().splitlines())['nr_throttled'])

def command(stage,dir,case,seed):
    callers,size,writes,ops=case
    return [BIN,stage,dir,str(ops),str(size),str(writes),str(seed),','.join(map(str,CPUS[:callers])),str(AUX)]

def make_run(lock,arm,case,rep):
    callers,size,writes,ops=case
    reservation=0 if arm=='append' else (256*1024 if size==64 else 12*1024*1024)
    seed=0x74007650+rep
    fcntl.flock(lock,fcntl.LOCK_EX)
    with tempfile.TemporaryDirectory(dir=ROOT,prefix='nazo-wal-panel-') as path:
        t=throttled()
        proc=subprocess.run(command('panel',path,case,seed),env=os.environ|{'NAZO_WAL_RESERVE_BYTES':str(reservation)},
            text=True,check=True,capture_output=True,timeout=25)
        z=json.loads(proc.stdout)
        z['throttled']=throttled()-t
    fcntl.flock(lock,fcntl.LOCK_UN)
    assert z['verified']==256 and z['errors']==0
    if arm=='reserve':
        assert max(z[s]['wal_bytes'] for s in ('before_rotation','before_reopen'))<reservation,(z,reservation)
        assert z['before_reopen']['allocated_bytes']>=reservation
    return z|dict(site=SITE,mount=MOUNT,elf=ELF,arm=arm,rep=rep,callers=callers,bytes=size,pct_write=writes,ops_per_window=ops,reserved=reservation)

def signature(r):
    events=('first','second')
    return (r['frames'],r['oracle'],*[r[s]['wal_bytes'] for s in ('before_rotation','after_rotation','before_reopen','after_reopen')],
        *[(r[e]['writes'],r[e]['ops'],r[e]['oracle']) for e in events])

def main():
    with open(LOCK,'a') as lock,open(D/'panel.jsonl','x') as out:
        for rep in range(3):
            cases=random.Random(7520+rep).sample(CASES,len(CASES))
            for i,case in enumerate(cases):
                order=('append','reserve') if (i+rep+SITE)%2 else ('reserve','append')
                rows=[make_run(lock,arm,case,rep) for arm in order]
                assert signature(rows[0])==signature(rows[1]),rows
                for r in rows:
                    out.write(json.dumps(r,separators=(',',':'))+'\n')
                    out.flush()
                throughput=lambda r:2*r['ops_per_window']*1e9/(r['first']['wall_ns']+r['second']['wall_ns'])
                print('PAIR',rep,case,[(r['arm'],round(throughput(r)),r['throttled']) for r in rows],flush=True)
    print('PANEL_DONE',SITE,flush=True)

if __name__=='__main__': main()
