"""Decide whether a busy home lane should borrow an unused WAL. Keep every fresh-directory result."""
import hashlib,itertools,json,os,resource,subprocess,sys,tempfile,time
from pathlib import Path
binary,sparse,out=map(lambda x:Path(x).resolve(),sys.argv[1:4]);out.mkdir()
cpus=sorted(os.sched_getaffinity(0));assert len(cpus)>=8
def sha(p):
    with open(p,"rb") as f:return hashlib.file_digest(f,"sha256").hexdigest()
jobs=[]
for kind in ("same","different","four-writers","eight-writers"):
    phases=("throughput",) if kind in ("same","different") else ("throughput","latency")
    for rep in range(4):
        for phase in phases:
            for spill in ((0,1) if rep%2==0 else (1,0)):jobs.append((kind,rep,phase,spill))
(out/"plan.json").write_text(json.dumps(dict(jobs=jobs,cpus=cpus,driver=sha(__file__),sparse=sha(sparse),bench=sha(binary)),separators=(",",":"))+"\n")
with (out/"rounds.jsonl").open("x") as f:
    for kind,r,phase,spill in jobs:
        with tempfile.TemporaryDirectory(dir=out) as tmp:
            db=str(Path(tmp)/"db")
            env=os.environ|dict(NAZO_STUDY_IDLE_LANE=str(spill),SPARSE_CPUS=",".join(map(str,cpus[:2])))
            if kind in ("same","different"):
                cmd=[str(sparse),db,kind,str(781920+r)]
            else:
                n=4 if kind=="four-writers" else 8
                cmd=[str(binary),"--engine","nazo_parallel","--threads",str(n),"--payload","4096","--work","changing_write",
                     "--pass",phase,"--operations",str(4096//n),"--keys","512","--seed",str(781920+r),"--shards","256",
                     "--directory",db,"--stop-mode","fixed","--cpus",",".join(map(str,cpus[:n]))]
            start=time.monotonic_ns();prior=resource.getrusage(resource.RUSAGE_CHILDREN)
            data=subprocess.check_output(cmd,env=env,timeout=180);row=json.loads(data)
            after=resource.getrusage(resource.RUSAGE_CHILDREN)
            summary=dict(kind=kind,rep=r,phase=phase,spill=spill,ops_s=row["ops_s"],cpu_ns_op=row["cpu_ns_op"],full_wall_ns=time.monotonic_ns()-start,
                         full_cpu_ns=round((after.ru_utime+after.ru_stime-prior.ru_utime-prior.ru_stime)*1e9),raw_sha=hashlib.sha256(data).hexdigest())
            if kind in ("same","different"):
                assert row["verified_keys"]==512 and row["ops"]==4096
                summary.update(active_wals=row["active_wals"],verified_keys=row["verified_keys"])
            else:
                assert row["data_valid"] and row["operations"]==4096 and row["oracle"]["recovered_full_payload_keys"]==512
                summary.update(oracle=row["oracle"],rss_pss=row["sampled_peak"],write=row["roles"]["write"]["api"])
            print(json.dumps(summary,separators=(",",":")),file=f,flush=True)
