"""Use #51's unchanged concentrated-expiry and large-response victim probes."""
import argparse, fcntl, hashlib, json, os, sys, time, traceback
from pathlib import Path
from types import SimpleNamespace

p=argparse.ArgumentParser(description=__doc__)
p.add_argument('--family',choices=['expiry','large'],required=True)
for flag in ['candidate','source','ref','out']:p.add_argument('--'+flag,type=Path,required=True)
a=p.parse_args()
sys.path.insert(0,str(a.source.resolve()/'round77'))
import study
a.out.mkdir(parents=True,exist_ok=False)
cpus=sorted(os.sched_getaffinity(0))
if len(cpus)<4:sys.exit('four allowed logical CPUs required')
cpus=cpus[:4];os.sched_setaffinity(0,cpus)
refs=json.loads((a.ref/'reference-build.json').read_text())['servers']
arms=['candidate','redis','valkey']
def sha(path):
    with open(path,'rb') as f:return hashlib.file_digest(f,'sha256').hexdigest()
binaries={'candidate':a.candidate.resolve()}
for name in arms[1:]:
    b=Path(refs[name]['binary']);assert sha(b)==refs[name]['binary_sha256'];binaries[name]=b
cfg=SimpleNamespace(**binaries,server_core=cpus[0],probe=cpus[2],aggressor=cpus[3],trace=False,preload=None,seconds=51)
cases=['expiry_none','expiry'] if a.family=='expiry' else ['idle','large']
rows=[]
for rep in range(5):
    rot=arms[rep%3:]+arms[:rep%3]
    for c in cases if rep%2==0 else cases[::-1]:
        for name in rot if rep%2==0 else rot[::-1]:rows.append([rep,c,name])
(a.out/'plan.json').write_text(json.dumps(dict(rows=rows,seconds=51,rate=2000,expected_offered=102000,cpus=cpus,family=a.family,source={str(p):sha(p) for p in [a.source/'round77/study.py',a.source/'server_harness.py',Path(__file__),*binaries.values()]},scope='Memory. Probe FIFO cap128. Expiry 65536 keys, real absolute deadline, control same values persistent. Large competing client is saturated, keeps its own work count and CPU. No equal-work comparison unless both populations match. p999 only when completed>=100000 per process. Server scheduling/maintenance durations unavailable on production ELF. CPU ticks from probe start to drain include housekeeping.')))
for rep,c,arm in rows:
    rid=f'{rep}-{c}-{arm}';target=a.out/(rid+'.json')
    if target.exists():raise RuntimeError('existing result')
    with open(study.LOCK,'a') as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        try:
            data=study.isolated(cfg,arm,c,rep,0)
            assert data['completed']+data['dropped']==data['offered']==102000 and data['errors']==0
            target.write_text(json.dumps(data))
            print(rid,data['completed'],data['dropped'],data['before_cutoff'],data['e2e_ns'],flush=True)
        except Exception:
            (a.out/(rid+'.failed')).write_text(traceback.format_exc())
            print(rid,'failed',flush=True)
sys.exit(int(bool(list(a.out.glob('*.failed')))))
