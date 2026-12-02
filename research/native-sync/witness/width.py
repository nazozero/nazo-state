"""Width-only control on a witnessed database. Business shards stay fixed at 256."""
import hashlib,itertools,json,os,resource,subprocess,sys,tempfile,time
from pathlib import Path
four,eight,out=map(lambda x:Path(x).resolve(),sys.argv[1:]);out.mkdir()
cpus=sorted(os.sched_getaffinity(0));assert len(cpus)>=8
def sha(p):
    with open(p,"rb") as f:return hashlib.file_digest(f,"sha256").hexdigest()
cells=[("w8",8,4096,"changing_write",512),("w4",4,4096,"changing_write",1024),
       ("m8",8,4096,"mixed20",1024),("w1s",1,64,"changing_write",1024)]
arms=("four","eight","kevy")
jobs=[(cell,n,size,op,num,r,phase,arm) for cell,n,size,op,num in cells for r in range(3)
      for phase in ("throughput","latency") for arm in arms[r:]+arms[:r]]
(out/"plan.json").write_text(json.dumps(dict(jobs=jobs,cpus=cpus,driver=sha(__file__),four=sha(four),eight=sha(eight)),separators=(",",":"))+"\n")
with (out/"rounds.jsonl").open("x") as f:
    for cell,n,size,op,num,r,phase,arm in jobs:
        with tempfile.TemporaryDirectory(dir=out) as folder:
            path=Path(folder)/"db"
            exe=eight if arm=="eight" else four
            cmd=[str(exe),"--engine","kevy" if arm=="kevy" else "nazo_parallel","--threads",str(n),"--payload",str(size),
                 "--work",op,"--pass",phase,"--operations",str(num),"--keys","512","--seed",str(932793+r),"--shards","256",
                 "--directory",str(path),"--stop-mode","fixed","--cpus",",".join(map(str,cpus[:n]))]
            start=time.monotonic_ns();prior=resource.getrusage(resource.RUSAGE_CHILDREN)
            data=subprocess.check_output(cmd,timeout=220);d=json.loads(data)
            after=resource.getrusage(resource.RUSAGE_CHILDREN)
            assert d["operations"]==n*num and d["data_valid"] and d["oracle"]["recovered_full_payload_keys"]==512
            file_stats=[p.stat() for p in path.rglob("*") if p.is_file()]
            row=dict(cell=cell,n=n*num,rep=r,phase=phase,arm=arm,ops_s=d["ops_s"],cpu_ns_op=d["cpu_ns_op"],
                     rss_pss=d["sampled_peak"],role={k:{m:v for m,v in value["api"].items() if m in ("samples","p95_ns","p99_ns","p999_ns")} for k,value in d["roles"].items() if "api" in value},
                     closed_files=len(file_stats),logical_bytes=sum(s.st_size for s in file_stats),allocated_bytes=sum(s.st_blocks*512 for s in file_stats),
                     full_wall_ns=time.monotonic_ns()-start,full_cpu_ns=round((after.ru_utime+after.ru_stime-prior.ru_utime-prior.ru_stime)*1e9),oracle=d["oracle"],raw_sha=hashlib.sha256(data).hexdigest())
            print(json.dumps(row,separators=(",",":")),file=f,flush=True)
