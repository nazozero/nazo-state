#!/usr/bin/env python3
"""Same client ELF: elapsed-time replay, exact work observer control, and one CPU positive control."""
import csv
import fcntl
import hashlib
import itertools
import json
import os
from pathlib import Path
import platform
import resource
import signal
import statistics
import subprocess
import sys
import time

import memory_panel as inherited

BASE = Path("/work")
OUT = BASE / "out"
LOCK = "/tmp/nazo-state-round5-timing.lock"
CLIENT = BASE / "build-harness/release/acceptance-closed"
SERVERS = {
    "candidate": BASE / "build-new/release/nazo-state-server",
    "legacy": BASE / "build-legacy/release/nazo-service-research",
}
SHA = {
    "candidate": "ce9613752e4dcde5eaca050302e612e53300a7e2",
    "legacy": "fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746",
}
NORMAL = "4,5,6,7,8"
ONE = "4"
MODES = ["throughput","clock","latency"]

def digest(p):
    return inherited.sha(p)

def save(path, value):
    with path.open("x") as f:
        print(json.dumps(value,indent=2),file=f)

def cmd(*args):
    return subprocess.check_output(args,text=True).strip()

def cpu():
    n=resource.getrusage(resource.RUSAGE_CHILDREN)
    return round((n.ru_utime+n.ru_stime)*1e9)

def probe(name):
    p=Path(name)
    return p.read_text().strip() if p.exists() else None

def jobs():
    for group, modes, repetitions in [
        ("seconds",["throughput","latency"],5),
        ("fixed",MODES,5),
        ("cpu-control",["throughput"],3),
    ]:
        for r in range(repetitions):
            order=modes[r%len(modes):]+modes[:r%len(modes)]
            if r%2: order=list(reversed(order))
            for j,mode in enumerate(order):
                arms=["candidate","legacy"] if (r+j)%2==0 else ["legacy","candidate"]
                budgets=[NORMAL] if group!="cpu-control" else ([ONE,NORMAL] if r%2==0 else [NORMAL,ONE])
                for cpu_mask,arm in itertools.product(budgets,arms):
                    work={"seconds":0,"fixed":25000,"cpu-control":8000}[group]
                    warm={"seconds":0,"fixed":1024,"cpu-control":1024}[group]
                    # Both second-window workloads exactly follow the prior phase settings.
                    sec="1.25" if mode=="throughput" else "2.25"
                    command=["taskset","-c",cpu_mask,str(CLIENT),"--engine","nazo-wire",
                        "--server",str(SERVERS[arm]),"--workload","read","--mode","memory","--keys","8192",
                        "--payload","4096","--threads","4","--pipeline","32","--io-threads","1",
                        "--warmup","0.35","--seconds",sec,"--seed",str(42+r),"--pass",mode,
                        "--fixed-batches",str(work),"--fixed-warmup-batches",str(warm),"--directory",str(BASE/"run-data")]
                    mid=f"{group}-{r+1}-{mode}-{arm}-c{len(cpu_mask.split(','))}"
                    yield dict(id=mid,group=group,rep=r+1,arm=arm,pass_name=mode,cpu_mask=cpu_mask,
                        fixed_worker_batches=work,warmup_worker_batches=warm,pipeline=32,command=command)

def main():
    if not {4,5,6,7,8,9} <= os.sched_getaffinity(0):
        raise ValueError("wrong inherited affinity for preregistered plan")
    plan_path=OUT/"plan.json"
    plan=dict(schema="c-next-memory-fixed-observer-v1",jobs=list(jobs()),inputs={
        "harness_elf":digest(CLIENT),"server_elfs":{k:digest(v) for k,v in SERVERS.items()},
        "source_commits":SHA,"harness_lock_sha256":digest(BASE/"harness/acceptance/Cargo.lock"),
        "candidate_lock_sha256":digest(BASE/"repo/Cargo.lock"),
        "historical_service_lock_sha256":digest(BASE/"legacy/research/75-service/Cargo.lock"),
        "frozen_source_manifest_sha256":digest(BASE/"repo/docs/convergence/source-manifest.json"),
        "server_source_archive_sha256":{name:digest(BASE/f"{name}.tar") for name in SHA},
        "study_src":{str(p):digest(p) for p in [
            Path(__file__).resolve(),BASE/"patch_harness.py",BASE/"patch_fixed.py",BASE/"memory_panel.py",
            *[(BASE/"harness/acceptance/closed"/(p+".rs")) for p in ["config","main","engines","resources","resp"]]
        ]},
    },environment={
        "uni":platform.uname()._asdict(),"cpuinfo":Path("/proc/cpuinfo").read_text().splitlines()[4],
        "affinity":sorted(os.sched_getaffinity(0)),"topology":cmd("lscpu","-p=CPU,CORE,SOCKET,NODE"),
        "cpu_max":probe("/sys/fs/cgroup/cpu.max"),"cpu_stat":probe("/sys/fs/cgroup/cpu.stat"),
        "memory_max":probe("/sys/fs/cgroup/memory.max"),"parent_cgroups_unknown":True,
        "physical_exclusivity_unverified":True,
        "rust":cmd("rustc","-Vv"),"clock_ticks":cmd("getconf","CLK_TCK"),
    })
    save(plan_path,plan)
    ps=digest(plan_path)
    print("plan",ps,flush=True)
    (OUT/"raw").mkdir()
    (BASE/"run-data").mkdir(exist_ok=True)
    # Keep the paired panel isolated from other measurement subprocesses.
    with open(LOCK,"a") as lock,(OUT/"fixed-rounds.jsonl").open("x") as out:
        for j in plan["jobs"]:
            name=j["id"]
            raw=OUT/"raw"
            stdout,stderr=raw/(name+".json"),raw/(name+".log")
            row={**j,"plan_sha256":ps,"client_elf_sha256":digest(CLIENT),
                "server_elf_sha256":digest(SERVERS[j["arm"]])}
            assert row["client_elf_sha256"]==plan["inputs"]["harness_elf"]
            assert row["server_elf_sha256"]==plan["inputs"]["server_elfs"][j["arm"]]
            print(name,flush=True)
            try:
                with stdout.open("xb") as o,stderr.open("xb") as e:
                    fcntl.flock(lock,fcntl.LOCK_EX)
                    try:
                        cpu0=cpu()
                        w0=time.monotonic_ns()
                        sched=probe("/sys/fs/cgroup/cpu.stat")
                        with subprocess.Popen(j["command"],stdout=o,stderr=e,start_new_session=True) as child:
                            try:
                                code=child.wait(timeout=120)
                            except BaseException:
                                os.killpg(child.pid,signal.SIGKILL)
                                child.wait()
                                raise
                        row.update(returncode=code,lifecycle_cpu_ns=cpu()-cpu0,lifecycle_wall_ns=time.monotonic_ns()-w0,
                                   cgroup_cpu_before=sched,cgroup_cpu_after=probe("/sys/fs/cgroup/cpu.stat"))
                    finally:
                        fcntl.flock(lock,fcntl.LOCK_UN)
                row.update(raw_sha256=digest(stdout),stderr_sha256=digest(stderr))
                if code: raise RuntimeError(f"exit {code}; see {stderr}")
                result=json.loads(stdout.read_text())
                row.update(inherited.evaluate(result,j))
                assert row["client_elf_sha256"]==digest(CLIENT)
                assert row["server_elf_sha256"]==digest(SERVERS[j["arm"]])
                if j["fixed_worker_batches"]:
                    assert row["operations"]==j["fixed_worker_batches"]*4*32
                    assert row["warmup_operations"]==j["warmup_worker_batches"]*4*32
                    assert len(result["result"]["measurement"]["workers"])==4
                    assert all(x["operations"]==j["fixed_worker_batches"]*32 for x in result["result"]["measurement"]["workers"])
                row["lifecycle_total_ns_op"]=row["lifecycle_cpu_ns"]/row["operations"]
            except BaseException as ex:
                row.update(error=repr(ex),correct=False)
                raise
            finally:
                print(json.dumps(row,separators=(",",":")),file=out,flush=True)
    print("complete",len(plan["jobs"]),flush=True)

if __name__=="__main__": main()

