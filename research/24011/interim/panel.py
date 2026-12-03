"""One preselected host, five pairs in U's AB BA AB BA AB order. No retries or exclusions."""
import csv,os,subprocess,tempfile,hashlib,json,platform
from pathlib import Path
home=Path('/fix24011');cpu=min(os.sched_getaffinity(0));os.sched_setaffinity(0,{cpu})
def digest(p):
    with open(p,'rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
wal=home/'data/checkpoint/nazo/state.wal'
before=digest(wal)
env=dict(cpu=cpu,kernel=platform.release(),fs=subprocess.check_output(['stat','-f','-c','%T',str(home)],text=True).strip(),wal=before,binaries={s:digest(home/'U'/s) for s in ['base','fixed','probe-base','probe-fixed']})
(home/'panel-env.json').write_text(json.dumps(env,indent=2))
for name,fields in [('write','ns cpu_ns rss_kib pss_kib reads writes read_p95 read_p99 write_p95 write_p99 checked'),('large','ns peak_kib lifecycle_ns checked')]:
    with (home/(name+'.csv')).open('x') as f:
        w=csv.writer(f);w.writerow(['round','position','arm',*fields.split()])
        for r in range(5):
            for pos,arm in enumerate(('base','fixed') if r%2==0 else ('fixed','base')):
                with tempfile.TemporaryDirectory(dir=home) as tmp:
                    exe=home/'U'/((('probe-' if name=='large' else '')+arm))
                    p=home/'data/checkpoint/nazo' if name=='large' else Path(tmp)
                    row=list(map(int,subprocess.check_output([exe,name,p],text=True).split()))
                    if name=='write':assert row[4:6]==[16000,4000] and row[-1]==256
                    else:assert row[-1]==8192
                    w.writerow([r,pos,arm,*row]);f.flush()
assert before==digest(wal)

