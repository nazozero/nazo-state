#!/usr/bin/env python3
"""Exact-work ordinary regression and Memory atomic-wire comparisons."""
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

BASE=Path("/work/atomic82")
OUT=BASE/"out"
LOCK="/tmp/nazo-state-round5-timing.lock"
CPU="4,5,6,7,8"
ORDINARY_CLIENT=Path("/work/build-harness/release/acceptance-closed")
MGET_CLIENT=Path("/work/multi81/build-client/release/acceptance-closed")
ATOMIC_CLIENT=BASE/"build-client/release/acceptance-closed"
CONTROL_SHA="5dbc22cd578c70971c2499f60a16648e2ecfaa9a"
CUMULATIVE_SHA="ce9613752e4dcde5eaca050302e612e53300a7e2"
sys.path.insert(0,"/work")
from memory_panel import evaluate, sha

CELLS=(
    ("mset2_64","changing_write",4,1,0,"mset",2),
    ("del2_64","write",4,1,0,"del",2),
    ("get64_cumulative","read",1,1,0,"",0),
    ("get64","read",1,1,0,"",0),
    ("set64","changing_write",1,1,0,"",0),
    ("exists1","read",1,1,1,"",0),
    ("get64_p32","read",4,32,0,"",0),
    ("mget2_64","read",4,1,0,"mget",2),
    ("del1_64","write",4,1,0,"del",1),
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
    p=Path("/work/multi81/refs/reference-build.json")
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

def make_plan(candidate_sha, parent_sha):
    assert all(re.fullmatch("[a-f0-9]{40}", value) for value in (candidate_sha, parent_sha))
    source={"old_negative_control":source_ref("baseline",CONTROL_SHA), "parent":source_ref("parent",parent_sha),
            "cumulative_baseline":source_ref("cumulative_baseline",CUMULATIVE_SHA),
            "candidate":source_ref("candidate",candidate_sha)}
    ref,ref_hash=refs()
    binaries={k:BASE/f"build-{k}/release/nazo-state-server" for k in ["parent","cumulative_baseline","candidate"]}
    binaries.update({k:Path(v["binary"]) for k,v in ref.items()})
    tools={"ordinary":ORDINARY_CLIENT,"mget":MGET_CLIENT,"atomic":ATOMIC_CLIENT}
    server_elf={k:sha(v) for k,v in binaries.items()}
    tool_elf={k:sha(v) for k,v in tools.items()}
    jobs=[]
    for cell,work,workers,pipe,arity,extension,width in CELLS:
        is_new=cell in ("mset2_64","del2_64")
        is_cumulative=cell=="get64_cumulative"
        surface="new_memory" if is_new else ("cumulative" if is_cumulative else "ordinary")
        tool={"mget":"mget","mset":"atomic","del":"atomic"}.get(extension,"ordinary")
        fixed,warm=(25000,1024) if extension else ((25000,256) if pipe>1 else (114688,4096))
        keys=(fixed+warm)*workers if extension=="del" else 8192
        for rep in range(1,6 if is_new else 7):
            modes=["throughput","latency"] if rep%2 else ["latency","throughput"]
            for i,mode in enumerate(modes):
                if is_new:
                    choices=["candidate","redis","valkey"]
                    at=(rep+i-1)%len(choices)
                    arms=choices[at:]+choices[:at]
                    if rep%2==0:
                        arms.reverse()
                else:
                    baseline="cumulative_baseline" if is_cumulative else "parent"
                    arms=[baseline,"candidate"] if (rep+i)%2 else ["candidate",baseline]
                for arm in arms:
                    row={"id":f"{cell}-{rep}-{mode}-{arm}","surface":surface,"tool":tool,"cell":cell,"rep":rep,"pass_name":mode,
                        "arm":arm,"workers":workers,"pipeline":pipe,"extension":extension,"key_arity":width,"configured_groups":keys,"value_bytes":64,
                        "batches_per_worker":fixed,"warmup_per_worker":warm}
                    row["command"]=["taskset","-c",CPU,str(tools[tool]),"--engine",arm if arm in ("redis","valkey") else "nazo-wire",
                        "--server",str(binaries[arm]),"--mode","memory","--workload",work,
                        "--keys",str(keys),"--payload","64","--threads",str(workers),
                        "--pipeline",str(pipe),"--wire-arity",str(arity),"--io-threads","1",
                        "--pass",mode,"--seconds","1","--warmup","0.35","--fixed-batches",str(fixed),
                        "--fixed-warmup-batches",str(warm),"--seed",str(0x825200+rep),
                        "--directory",str(BASE/"run-data")]
                    if extension:
                        row["command"]+=[f"--wire-{extension}",str(width)]
                    jobs.append(row)
    return dict(schema="atomic-wire-fixed-work-v1",jobs=jobs,source=source,
        ordinary_guardrails={"ops_per_s_min":.95,"cpu_or_rss_or_pss_ratio_max":1.05,"tail_ratio_max":1.10},
        results_scope="Memory only; no storage write durability, no open-load claim",
        reference_build_json_sha256=ref_hash,references=ref,
        reader_source_sha256={str(p):sha(p) for p in [Path(__file__),BASE/"patch_atomic_client.py",Path("/work/multi81/patch_mget.py"),Path("/work/patch_harness.py"),
            Path("/work/patch_fixed.py"),Path("/work/memory_panel.py"),Path("/work/repo/acceptance/verify.py"),
            *[BASE/"harness/acceptance/closed"/f for f in ["main.rs","config.rs","engines.rs","resp.rs","resources.rs"]]]},
        server_elfs=server_elf,client_elfs=tool_elf,
        environment={"affinity":sorted(os.sched_getaffinity(0)),"taskset":CPU,"kernel":platform.uname()._asdict(),
            "model":Path("/proc/cpuinfo").read_text().splitlines()[4],"topology":output("lscpu","-p=CPU,CORE,SOCKET,NODE"),
            "cpu_max":file("/sys/fs/cgroup/cpu.max"),"memory_max":file("/sys/fs/cgroup/memory.max"),
            "clk_tck":output("getconf","CLK_TCK"),"storage_fstype":output("stat","-f","-c","%T",str(BASE)),"rust":output("rustc","-Vv"),"gcc":output("gcc","--version"),
            "physical_exclusivity_unverified":True,"hidden_cgroup_ancestors_unknown":True})

def main():
    a=argparse.ArgumentParser()
    a.add_argument("--candidate-sha",required=True)
    a.add_argument("--parent-sha",required=True)
    p=a.parse_args()
    assert {4,5,6,7,8,9} <= os.sched_getaffinity(0)
    plan=make_plan(p.candidate_sha,p.parent_sha)
    assert len(plan["jobs"])==228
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
                assert row["client_elf_sha256"]==plan["client_elfs"][j["tool"]]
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
                ext=j["extension"]
                if ext:
                    assert answer["config"][f"wire_{ext}"]==j["key_arity"]
                    final_keys=j["configured_groups"]*(j["key_arity"] if ext in ("mset","del") else 1)
                    assert row["verified_keys"]==final_keys
                    row["verified_command_replies"]=row["operations"]+row["warmup_operations"]
                    if ext=="mget":
                        row["directly_verified_positions"]=(row["verified_command_replies"]+8)*j["key_arity"]
                    if ext=="del":
                        assert row["verified_command_replies"]==j["configured_groups"]
                        assert answer["result"]["oracle"]["changed_keys"]==j["configured_groups"]
                row["lifecycle_ns_op"]=row["lifecycle_cpu_ns"]/row["operations"]
            except BaseException as ex:
                row.update(correct=False,error=repr(ex))
                if isinstance(ex,(KeyboardInterrupt,SystemExit)):
                    raise
            finally:
                print(json.dumps(row,separators=(",",":")),file=dst,flush=True)
    print("complete",len(plan["jobs"]),flush=True)

if __name__=="__main__":
    main()





