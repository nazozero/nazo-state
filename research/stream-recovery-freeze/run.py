"""Usage: run.py PATH/TO/EXISTING_LARGE_NAZO_DIR full|large. Run beside both ELFs, in a fresh directory."""
import csv, hashlib, json, os, platform, subprocess, sys
from pathlib import Path
here=Path.cwd()
cpu=min(os.sched_getaffinity(0));os.sched_setaffinity(0,{cpu})
large=Path(sys.argv[1])
def digest(p):
    with p.open('rb') as f:
        return hashlib.file_digest(f,'sha256').hexdigest()
def first(paths):
    return next((p.read_text().strip() for s in paths if (p:=Path(s)).exists()),None)
def call(*args):
    return subprocess.check_output(args,text=True).strip()
cases={'large':large}
if sys.argv[2]=='full':
    call(here/'base','seed',here)
    cases.update(short=here/'short',generic=here/'generic',memory=here)
files=[p/'state.wal' for name,p in cases.items() if name!='memory']
before={str(p):digest(p) for p in files}
env=dict(host=platform.node(),kernel=platform.release(),machine=platform.machine(),cpu=cpu,
    quota=first(['/sys/fs/cgroup/cpu.max','/sys/fs/cgroup/cpu/cpu.cfs_quota_us']),
    period=first(['/sys/fs/cgroup/cpu/cpu.cfs_period_us']),wal=before,
    binaries={n:digest(here/n) for n in ('base','candidate')})
Path('env.json').write_text(json.dumps(env,indent=2))
with open('split.csv','x',newline='') as f:
    w=csv.writer(f);w.writerow('case round position arm ns peak_kib lifecycle_ns checked'.split())
    for name,path in cases.items():
        expected=None
        for r in range(4):
            arms=('base','candidate') if r%2==0 else ('candidate','base')
            for pos,arm in enumerate(arms):
                t,peak,total,count=map(int,call(here/arm,name,path).split())
                if expected is None:expected=count
                assert count==expected and (name=='memory' or count==8192)
                w.writerow([name,r,pos,arm,t,peak,total,count]);f.flush()
assert before=={str(p):digest(p) for p in files}

