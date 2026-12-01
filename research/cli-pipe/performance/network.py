#!/usr/bin/env python3
"""Six fixed-work paired Linux RESP2 processes per operation and observer mode."""
import fcntl
import json
import os
from pathlib import Path
import platform
import resource
import signal
import subprocess
import sys
import time

BASE=Path("/work/pipe80")
OUT=BASE/"out"
LOCK="/tmp/nazo-state-round5-timing.lock"
CLIENT=Path("/work/build-harness/release/acceptance-closed")
sys.path.insert(0,"/work")
from memory_panel import evaluate, sha

SHA={
    "baseline":"ce9613752e4dcde5eaca050302e612e53300a7e2",
    "candidate":"0d1eb1797eabfb53162427b5aeb8112b48b63e57",
}
SERVERS={k:BASE/f"build-{k}/release/nazo-state-server" for k in SHA}
CPU="4,5,6,7,8"
CELLS=[
    ("get64","read",1,1,0),
    ("set64","changing_write",1,1,0),
    ("exists1","read",1,1,1),
    ("get64_p32","read",4,32,0),
]

def sh(*args):
    return subprocess.check_output(args,text=True).strip()

def stat(path):
    p=Path(path)
    return p.read_text().strip() if p.exists() else None

def cpu():
    t=resource.getrusage(resource.RUSAGE_CHILDREN)
    return round((t.ru_utime+t.ru_stime)*1e9)

def receipt():
    jobs=[]
    for cell,work,workers,pipeline,arity in CELLS:
        warm,batches=(4096,114688) if pipeline==1 else (256,25000)
        for rep in range(1,7):
            modes=["throughput","latency"] if rep%2 else ["latency","throughput"]
            for i,mode in enumerate(modes):
                arms=["baseline","candidate"] if (rep+i)%2 else ["candidate","baseline"]
                for arm in arms:
                    job={"id":f"{cell}-{rep}-{mode}-{arm}","cell":cell,"rep":rep,"pass_name":mode,"arm":arm,
                        "workers":workers,"pipeline":pipeline,"batches_per_worker":batches,"warmup_per_worker":warm}
                    job["command"]=["taskset","-c",CPU,str(CLIENT),"--engine","nazo-wire","--server",str(SERVERS[arm]),
                        "--mode","memory","--workload",work,"--keys","8192","--payload","64","--threads",str(workers),
                        "--pipeline",str(pipeline),"--wire-arity",str(arity),"--pass",mode,"--seconds","1",
                        "--warmup","0.35","--fixed-batches",str(batches),"--fixed-warmup-batches",str(warm),
                        "--seed",str(0x805100+rep),"--directory",str(BASE/"run-data")]
                    jobs.append(job)
    return {"schema":"cli-crlf-performance-v1","jobs":jobs,
        "candidate_baseline":SHA,"server_archives":{k:sha(BASE/f"{k}.tar") for k in SHA},
        "source_receipts":{k:{p:sha(BASE/k/p) for p in ["Cargo.lock","Cargo.toml","src/lib.rs",
            "crates/nazo-state-server/Cargo.toml","crates/nazo-state-server/src/resp.rs","crates/nazo-state-server/src/main.rs"]} for k in SHA},
        "harness_sources":{str(p):sha(p) for p in [
            Path("/work/patch_fixed.py"),Path("/work/patch_harness.py"),Path("/work/memory_panel.py"),
            *[Path("/work/harness/acceptance/closed")/p for p in ["main.rs","config.rs","engines.rs","resp.rs","resources.rs"]],
            Path("/work/harness/acceptance/Cargo.lock"),Path("/work/repo/acceptance/verify.py"),
        ]},"harness_elf":sha(CLIENT),"driver_sha256":sha(Path(__file__)),
        "server_elfs":{k:sha(v) for k,v in SERVERS.items()},
        "environment":{"affinity":sorted(os.sched_getaffinity(0)),"per_job_affinity":CPU,
            "uname":platform.uname()._asdict(),"rust":sh("rustc","-Vv"),"cc":sh("gcc","--version"),
            "cpu_model":Path("/proc/cpuinfo").read_text().splitlines()[4],
            "topology":sh("lscpu","-p=CPU,CORE,SOCKET,NODE"),
            "cpu_max":stat("/sys/fs/cgroup/cpu.max"),"cpu_stat":stat("/sys/fs/cgroup/cpu.stat"),
            "memory_max":stat("/sys/fs/cgroup/memory.max"),"clk_tck":sh("getconf","CLK_TCK"),
            "physical_exclusivity_unverified":True,"hidden_ancestors_unknown":True}}

def main():
    assert {4,5,6,7,8,9} <= os.sched_getaffinity(0), "controlled guest CPU 4–9"
    plan=receipt()
    assert len(plan["jobs"])==96
    p=OUT/"plan.json"
    with p.open("x") as f:
        print(json.dumps(plan,indent=2),file=f)
    i=sha(p)
    (BASE/"run-data").mkdir()
    raw=OUT/"raw"
    raw.mkdir()
    print("plan",i,flush=True)
    with open(LOCK,"a") as lock,(OUT/"rounds.jsonl").open("x") as dst:
        for j in plan["jobs"]:
            print(j["id"],flush=True)
            stdout,stderr=(raw/(j["id"]+ext) for ext in [".json",".log"])
            row=j|{"plan_sha256":i,"client_elf_sha256":sha(CLIENT),
                "server_elf_sha256":sha(SERVERS[j["arm"]])}
            try:
                assert row["client_elf_sha256"]==plan["harness_elf"]
                assert row["server_elf_sha256"]==plan["server_elfs"][j["arm"]]
                with stdout.open("xb") as o,stderr.open("xb") as e:
                    fcntl.flock(lock,fcntl.LOCK_EX)
                    try:
                        c0,t0=cpu(),time.monotonic_ns()
                        cgroup0=stat("/sys/fs/cgroup/cpu.stat")
                        with subprocess.Popen(j["command"],stdout=o,stderr=e,start_new_session=True) as child:
                            try:
                                code=child.wait(timeout=120)
                            except BaseException:
                                os.killpg(child.pid,signal.SIGKILL)
                                child.wait()
                                raise
                        row.update(lifecycle_cpu_ns=cpu()-c0,lifecycle_wall_ns=time.monotonic_ns()-t0,
                                   cgroup_cpu_before=cgroup0,cgroup_cpu_after=stat("/sys/fs/cgroup/cpu.stat"),
                                   returncode=code)
                    finally:
                        fcntl.flock(lock,fcntl.LOCK_UN)
                row.update(raw_sha256=sha(stdout),stderr_sha256=sha(stderr))
                if code:
                    raise RuntimeError(f"exit {code} {stderr}")
                answer=json.loads(stdout.read_text())
                row.update(evaluate(answer,j))
                expect=j["workers"]*j["pipeline"]
                assert row["operations"]==expect*j["batches_per_worker"]
                assert row["warmup_operations"]==expect*j["warmup_per_worker"]
                for w in answer["result"]["measurement"]["workers"]:
                    assert w["operations"]==j["pipeline"]*j["batches_per_worker"]
                row["lifecycle_ns_op"]=row["lifecycle_cpu_ns"]/row["operations"]
            except BaseException as exc:
                row.update(correct=False,error=repr(exc))
                raise
            finally:
                print(json.dumps(row,separators=(",",":")),file=dst,flush=True)
    print("complete",len(plan["jobs"]),flush=True)

if __name__=="__main__":
    main()

