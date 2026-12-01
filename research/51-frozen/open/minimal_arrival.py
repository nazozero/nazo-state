"""Replay a published wire case, using its original checked workload and immutable seed.

This is a new diagnostic run. The original attempt and its pair remain in the archive.
"""
import argparse,fcntl,json,os,subprocess,sys,zipfile
from pathlib import Path
p=argparse.ArgumentParser(description=__doc__)
p.add_argument('archive',type=Path);p.add_argument('case',help='for example 04-60000-nazo')
p.add_argument('--server',required=True,type=Path);p.add_argument('--driver',required=True,type=Path)
p.add_argument('--study',required=True,type=Path,help='pinned 49d1cd59 research/75-service')
p.add_argument('--out',required=True,type=Path)
a=p.parse_args()
sys.path.insert(0,str(a.study.resolve()/'round77'))
import study
with zipfile.ZipFile(a.archive) as z:
    plan=json.loads(z.read('run/plan.json'))
    old=json.loads(z.read('run/'+a.case+'/receipt.json'))
    rep,rate,arm=a.case.split('-');assert dict(rep=int(rep),rate=int(rate),engine=arm) in plan['rows']
cpus=sorted(os.sched_getaffinity(0))[:len(plan['resources'])]
assert len(cpus)==len(plan['resources'])
os.sched_setaffinity(0,cpus)
a.out.mkdir(parents=True,exist_ok=False)
with open(study.LOCK,'a') as lock:
    fcntl.flock(lock,fcntl.LOCK_EX)
    sync=plan['mode']=='sync'
    data=a.out/'data';data.mkdir()
    with study.server(arm,a.server.resolve(),cpus[0],512,sync=sync,directory=data) as (addr,proc):
        argv=old['argv'].copy()
        argv[:3]=[str(a.driver.resolve()),'%s:%d'%addr,str(proc.pid)]
        argv[7]=str(cpus[1]);argv[8]=','.join(map(str,cpus[2:]*2))
        (a.out/'context.json').write_text(json.dumps(dict(source=plan['candidate'],original_case=a.case,original_argv=old['argv'],argv=argv,mode=plan['mode'],diagnostic=True)))
        with (a.out/'stdout.json').open('x') as out,(a.out/'stderr.log').open('x') as err:
            subprocess.run(argv,stdout=out,stderr=err,check=True)
