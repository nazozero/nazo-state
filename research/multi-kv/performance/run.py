#!/usr/bin/env python3
"""Exact-work ordinary regression and MGET deployment confirmations."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import platform
import re
import resource
import signal
import subprocess
import sys
import time

BASE=Path("/work/multi81")
OUT=BASE/"out"
LOCK="/tmp/nazo-state-round5-timing.lock"
CPU="4,5,6,7,8"
ORDINARY_CLIENT=Path("/work/build-harness/release/acceptance-closed")
MGET_CLIENT=BASE/"build-client/release/acceptance-closed"
BASELINE_SHA="87f0b5067c5d2fd50e8346ae33754f692fdf8cb9"
sys.path.insert(0,"/work")
from memory_panel import evaluate, sha
NAMES=("baseline","candidate","redis","valkey")

CELLS=(
    ("get64","read",1,1,0,0,64),
    ("set64","changing_write",1,1,0,0,64),
    ("exists1","read",1,1,1,0,64),
    ("get64_p32","read",4,32,0,0,64),
    ("mget2_64","read",4,1,0,2,64),
    ("mget8_4k","read",4,1,0,8,4096),
)

def output(*args):
    return subprocess.check_output(args,text=True).strip()

def file(path):
    z=Path(path)
    return z.read_text().strip() if z.exists() else None

def rusage_cpu():
    r=resource.getrusage(resource.RUSAGE_CHILDREN)
    return round((r.ru_utime+r.ru_stime)*1e9)

def refs():
    p=BASE/"refs/reference-build.json"
    r=json.loads(p.read_text())
    pins=json.loads(Path("/work/repo/acceptance/versions.json").read_text())
    evidence={}
    for name,val in r["servers"].items():
        expected=pins[name]
        assert val["commit"]==expected["commit"]
        assert val["argv"]==["make","-j4","BUILD_TLS=no"]
        assert expected["version"] in val["version"] and "jemalloc" in val["version"]
        assert sha(Path(val["binary"]))==val["binary_sha256"]
        import hashlib
        tree_entries=json.dumps(val["tracked_sha256"],sort_keys=True,separators=(",",":")).encode()
        evidence[name]={k:v for k,v in val.items() if k!="tracked_sha256"}|{
            "tracked_files":len(val["tracked_sha256"]),"tracked_file_map_sha256":hashlib.sha256(tree_entries).hexdigest()}
    assert set(evidence)=={"redis","valkey"}
    return evidence,sha(p)

def source_ref(arm,sha_value):
    arc=BASE/f"{arm}.tar"
    with arc.open("rb") as content:
        commit=subprocess.check_output(["git","get-tar-commit-id"],stdin=content,text=True).strip()
    assert sha_value==commit
    return {"commit":commit,"archive_sha256":sha(arc),"cargo_lock_sha256":sha(BASE/arm/"Cargo.lock"),
        "server_engine_source_sha256":sha(BASE/arm/"crates/nazo-state-server/src/engine.rs")}

def make_plan(candidate_sha):
    assert re.fullmatch("[a-f0-9]{40}",candidate_sha)
    source={"baseline":source_ref("baseline",BASELINE_SHA),"candidate":source_ref("candidate",candidate_sha)}
    ref,ref_hash=refs()
    binaries={k:BASE/f"build-{k}/release/nazo-state-server" for k in ["baseline","candidate"]}
    binaries.update({k:Path(v["binary"]) for k,v in ref.items()})
    tools={"ordinary":ORDINARY_CLIENT,"mget":MGET_CLIENT}
    server_elf={k:sha(v) for k,v in binaries.items()}
    tool_elf={k:sha(v) for k,v in tools.items()}
    jobs=[]
    for cell,work,workers,pipe,arity,mget,size in CELLS:
        surface="mget" if mget else "ordinary"
        fixed,warm=(25000,1024) if mget else ((25000,256) if pipe>1 else (114688,4096))
        for rep in range(1,(6 if mget else 7)):
            modes=["throughput","latency"] if rep%2 else ["latency","throughput"]
            for i,mode in enumerate(modes):
                if mget:
                    choices=["candidate","redis","valkey"]
                    at=(rep+i-1)%len(choices)
                    arms=choices[at:]+choices[:at]
                    if rep%2==0:
                        arms.reverse()
                else:
                    arms=["baseline","candidate"] if (rep+i)%2 else ["candidate","baseline"]
                for arm in arms:
                    row={"id":f"{cell}-{rep}-{mode}-{arm}","scope":surface,"cell":cell,"rep":rep,"pass_name":mode,
                        "arm":arm,"workers":workers,"pipeline":pipe,"mget_keys":mget,"value_bytes":size,
                        "batches_per_worker":fixed,"warmup_per_worker":warm}
                    row["command"]=["taskset","-c",CPU,str(tools[surface]),"--engine",arm if arm in ("redis","valkey") else "nazo-wire",
                        "--server",str(binaries[arm]),"--mode","memory","--workload",work,
                        "--keys","8192","--payload",str(size),"--threads",str(workers),
                        "--pipeline",str(pipe),"--wire-arity",str(arity),"--io-threads","1",
                        "--pass",mode,"--seconds","1","--warmup","0.35","--fixed-batches",str(fixed),
                        "--fixed-warmup-batches",str(warm),"--seed",str(0x815100+rep),
                        "--directory",str(BASE/"run-data")]
                    if mget:
                        row["command"]+=["--wire-mget",str(mget)]
                    jobs.append(row)
    return dict(schema="multi-kv-fixed-work-v1",jobs=jobs,source=source,
        ordinary_guardrails={"ops_per_s_min":.95,"cpu_or_rss_or_pss_ratio_max":1.05,"tail_ratio_max":1.10},
        results_scope="Memory only; no storage write durability, no open-load claim",
        reference_build_json_sha256=ref_hash,references=ref,
        reader_source_sha256={str(p):sha(p) for p in [Path(__file__),BASE/"patch_mget.py",Path("/work/patch_harness.py"),
            Path("/work/patch_fixed.py"),Path("/work/memory_panel.py"),Path("/work/repo/acceptance/verify.py"),
            *[BASE/"harness/acceptance/closed"/f for f in ["main.rs","config.rs","engines.rs","resp.rs","resources.rs"]]]},
        server_elfs=server_elf,client_elfs=tool_elf,
        environment={"affinity":sorted(os.sched_getaffinity(0)),"taskset":CPU,"kernel":platform.uname()._asdict(),
            "model":Path("/proc/cpuinfo").read_text().splitlines()[4],"topology":output("lscpu","-p=CPU,CORE,SOCKET,NODE"),
            "cpu_max":file("/sys/fs/cgroup/cpu.max"),"memory_max":file("/sys/fs/cgroup/memory.max"),
            "clk_tck":output("getconf","CLK_TCK"),"rust":output("rustc","-Vv"),"gcc":output("gcc","--version"),
            "physical_exclusivity_unverified":True,"hidden_cgroup_ancestors_unknown":True})

def main():
    a=argparse.ArgumentParser()
    a.add_argument("--candidate-sha",required=True)
    p=a.parse_args()
    assert {4,5,6,7,8,9} <= os.sched_getaffinity(0)
    plan=make_plan(p.candidate_sha)
    assert len(plan["jobs"])==156
    plan_path=OUT/"plan.json"
    with plan_path.open("x") as z:
        print(json.dumps(plan,indent=2),file=z)
    plan_sha=sha(plan_path)
    (BASE/"run-data").mkdir()
    raw=OUT/"raw"
    raw.mkdir()
    print("plan",plan_sha,flush=True)
    with open(LOCK,"a") as lock,(OUT/"rounds.jsonl").open("x") as dst:
        for j in plan["jobs"]:
            print(j["id"],flush=True)
            stdout,stderr=(raw/(j["id"]+d) for d in [".json",".log"])
            server=Path(j["command"][j["command"].index("--server")+1])
            client=Path(j["command"][3])
            row=j|{"plan_sha256":plan_sha,"server_elf_sha256":sha(server),"client_elf_sha256":sha(client)}
            try:
                assert row["server_elf_sha256"]==plan["server_elfs"][j["arm"]]
                assert row["client_elf_sha256"]==plan["client_elfs"][j["scope"]]
                with stdout.open("xb") as o,stderr.open("xb") as e:
                    fcntl.flock(lock,fcntl.LOCK_EX)
                    try:
                        c0,w0=rusage_cpu(),time.monotonic_ns()
                        quota=file("/sys/fs/cgroup/cpu.stat")
                        with subprocess.Popen(j["command"],stdout=o,stderr=e,start_new_session=True) as child:
                            try:
                                code=child.wait(timeout=160)
                            except BaseException:
                                os.killpg(child.pid,signal.SIGKILL)
                                child.wait()
                                raise
                        row.update(returncode=code,lifecycle_cpu_ns=rusage_cpu()-c0,
                            lifecycle_wall_ns=time.monotonic_ns()-w0,
                            cgroup_cpu_before=quota,cgroup_cpu_after=file("/sys/fs/cgroup/cpu.stat"))
                    finally:
                        fcntl.flock(lock,fcntl.LOCK_UN)
                row.update(raw_sha256=sha(stdout),stderr_sha256=sha(stderr))
                if code:
                    raise RuntimeError(f"exit {code}; {stderr}")
                answer=json.loads(stdout.read_text())
                row.update(evaluate(answer,j))
                per=j["pipeline"]*j["workers"]
                assert row["operations"]==per*j["batches_per_worker"]
                assert row["warmup_operations"]==per*j["warmup_per_worker"]
                workers=answer["result"]["measurement"]["workers"]
                assert len(workers)==j["workers"] and all(w["operations"]==j["pipeline"]*j["batches_per_worker"] for w in workers)
                if j["mget_keys"]:
                    assert answer["config"]["wire_mget"]==j["mget_keys"]
                    row["directly_verified_positions"]=(row["operations"]+row["warmup_operations"]+8)*j["mget_keys"]
                row["lifecycle_ns_op"]=row["lifecycle_cpu_ns"]/row["operations"]
            except BaseException as ex:
                row.update(correct=False,error=repr(ex))
                raise
            finally:
                print(json.dumps(row,separators=(",",":")),file=dst,flush=True)
    print("complete",len(plan["jobs"]),flush=True)

if __name__=="__main__":
    main()

