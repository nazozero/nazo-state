"""Fixed RTE validation of the combined V2, plain Nazo, matched V1 and official Kevy."""
from pathlib import Path
import argparse, fcntl, hashlib, itertools, json, os, resource, subprocess, tempfile, time

def sha(path):
    with Path(path).open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()

def main():
    p=argparse.ArgumentParser()
    p.add_argument("v2",type=Path)
    p.add_argument("v1",type=Path)
    p.add_argument("out",type=Path)
    p.add_argument("--cores",default="182,184,186,188,183,185,187,189")
    a=p.parse_args()
    out=a.out.resolve();out.mkdir()
    cpus=list(map(int,a.cores.split(",")))
    assert set(cpus)<=os.sched_getaffinity(0)
    cases=[("four4k",4,4096,"changing_write",1024),("one4k",1,4096,"changing_write",1024),
           ("four64mixed",4,64,"mixed20",2048),("four4kmixed",4,4096,"mixed20",2048),
           ("eight4k",8,4096,"changing_write",512)]
    arms=["v2","v1","plain","kevy"]
    # Two balanced four-order Williams squares; each arm occupies every position twice.
    orders=[]
    for cycle in range(2):
        for r in range(4):
            o=[arms[(i+r)%4] for i in (0,1,3,2)]
            orders.append(o if not cycle else o[::-1])
    jobs=[]
    for cell,n,size,op,budget in cases:
        for rep,order in enumerate(orders):
            for phase in (("throughput","latency") if rep%2==0 else ("latency","throughput")):
                for arm in order:
                    jobs.append((cell,n,size,op,budget,rep,phase,arm))
    for rep,order in enumerate((["v2","plain","kevy"],["kevy","plain","v2"])):
        for arm in order:
            jobs.append(("tail100k",4,4096,"changing_write",25000,rep,"latency",arm))
    binary={k:(a.v1 if k=="v1" else a.v2).resolve() for k in arms}
    plan={"v1_elf":sha(a.v1),"v2_elf":sha(a.v2),"runner":sha(__file__),"cpu":cpus,"jobs":jobs,
          "start_ns":time.time_ns(),"host":list(os.uname())}
    (out/"plan.json").write_text(json.dumps(plan,separators=(",",":"))+"\n")
    with (out/"rounds.jsonl").open("x") as log,open("/tmp/nazo-state-round5-timing.lock","a") as lock:
        for cell,n,size,op,budget,rep,phase,arm in jobs:
            with tempfile.TemporaryDirectory(prefix="db-",dir=out) as directory:
                role=("nazo_parallel" if arm in ("v1","v2") else "nazo" if arm=="plain" else "kevy")
                args=["taskset","-c",",".join(map(str,cpus[:max(5,n)])),str(binary[arm]),
                      "--engine",role,"--threads",str(n),"--payload",str(size),"--work",op,"--pass",phase,
                      "--operations",str(budget),"--keys","512","--seed",str(0x865a1000+rep),
                      "--shards","256","--directory",str(Path(directory)/"state"),"--stop-mode","fixed","--cpus",",".join(map(str,cpus[:n]))]
                fcntl.flock(lock,fcntl.LOCK_EX)
                begin=time.monotonic_ns()
                before=resource.getrusage(resource.RUSAGE_CHILDREN)
                run=subprocess.run(args,capture_output=True,timeout=240,env=os.environ|{"NAZO_STUDY_WAL_ROUTE":"worker"})
                after=resource.getrusage(resource.RUSAGE_CHILDREN)
                elapsed=time.monotonic_ns()-begin
                fcntl.flock(lock,fcntl.LOCK_UN)
                if run.returncode:
                    raise RuntimeError((arm,cell,rep,phase,run.returncode,run.stderr.decode()[-800:]))
                r=json.loads(run.stdout)
                assert r["data_valid"] and r["oracle"]["clean_reopen"]
                assert r["oracle"]["live_full_payload_keys"]==r["oracle"]["recovered_full_payload_keys"]==512
                assert r["operations"]==n*budget and r["config"]["pass"]==phase and r["config"]["engine"]==role
                row={"cell":cell,"rep":rep,"phase":phase,"arm":arm,"n":n*budget,"ops_s":r["ops_s"],"cpu_ns_op":r["cpu_ns_op"],
                     "rss_kib":r["sampled_peak"]["rss_kib"],"pss_kib":r["sampled_peak"]["pss_kib"],
                     "roles":{k:{q:v for q,v in m["api"].items() if q in ("count","samples","p95_ns","p99_ns","p999_ns")} for k,m in r["roles"].items() if isinstance(m,dict) and "api" in m},
                     "logical_mutations":r["logical_mutations"],"oracle":r["oracle"],"raw_sha256":hashlib.sha256(run.stdout).hexdigest(),
                     "full_wall_ns":elapsed,"full_cpu_ns":round((after.ru_stime+after.ru_utime-before.ru_stime-before.ru_utime)*1e9)}
                print(json.dumps(row,separators=(",",":")),file=log,flush=True)
    assert len(jobs)==326

if __name__=="__main__":
    main()
