#!/usr/bin/env python3
"""Isolated release consumers and native fixed-work independent paired panel."""
import argparse
import datetime
import fcntl
from itertools import groupby
import hashlib
import json
import os
from pathlib import Path
import platform
import select
import subprocess
import tarfile
import time

HERE = Path(__file__).resolve().parent
LOCK = "/tmp/nazo-state-round5-timing.lock"
BASE = "c0e4b1f21f1eb214c9b0a956e886fdca0f468d61"
ARMS = ["baseline", "candidate"]

def sha(path):
    with Path(path).open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()

def stdout(*args):
    return subprocess.check_output(args,text=True).strip()

def write_json(path, doc):
    with path.open("x") as f:
        print(json.dumps(doc,indent=2), file=f)

def build(args):
    src = args.build_root/args.arm/"source"
    target = src.parent/"target"
    src.mkdir(parents=True)
    args.out.mkdir(exist_ok=True, parents=True)
    elf_dir = args.out/"elfs"
    elf_dir.mkdir(exist_ok=True)
    revision = stdout("git","-C",args.repo,"rev-parse",args.sha+"^{commit}")
    if args.arm == "baseline":
        assert revision == BASE
    tree = stdout("git","-C",args.repo,"rev-parse",revision+"^{tree}")
    command = ["git","-C",args.repo,"archive",revision,"Cargo.toml","Cargo.lock","rust-toolchain.toml","README.md","src","crates"]
    with subprocess.Popen(command,stdout=subprocess.PIPE) as proc:
        with tarfile.open(fileobj=proc.stdout,mode="r|") as archive:
            archive.extractall(src, filter="data")
        assert proc.wait() == 0
    cargo = ["cargo","+1.100.0","build","--locked","--release","-p","nazo-state","--lib","-j1"]
    doc = {"source":revision,"tree":tree,"core_tree":stdout("git","-C",args.repo,"rev-parse",revision+":src"),
           "lock":sha(src/"Cargo.lock"),"manifest":sha(src/"Cargo.toml"),"rustc":stdout("rustc","+1.100.0","-Vv"),
           "cargo":stdout("cargo","+1.100.0","--version"),"cargo_command":cargo,"source_path":str(src),
           "native_driver":sha(HERE/"native.rs"),"consumer_driver":sha(HERE/"consumer.rs"),"elfs":{}}
    assert "release: 1.100.0" in doc["rustc"]
    assert not os.environ.get("RUSTFLAGS") and not os.environ.get("CARGO_ENCODED_RUSTFLAGS")
    with (args.out/(args.arm+"-build.log")).open("x") as log:
        subprocess.run(cargo, cwd=src,env=os.environ | {"CARGO_TARGET_DIR":str(target)}, stdout=log,stderr=subprocess.STDOUT,check=True)
        release=target/"release"
        lib=release/"libnazo_state.rlib"
        assert lib.is_file()
        depdirs=sorted({str(p.parent) for p in release.rglob("*.rlib")})
        variants=[("common","native",[]),("common-count","native",["alloc_probe"]),
                  ("consumer-ordinary","consumer",["ordinary"]),("consumer-static2","consumer",["static_two"]),
                  ("consumer-dynamic","consumer",["dynamic_api"])]
        for name,src_name,cfg in variants:
            exe=elf_dir/(args.arm+"-"+name)
            cmd=["rustc","+1.100.0","--edition=2024","--crate-name",src_name,
                 "-Copt-level=3","-Clto=thin","-Ccodegen-units=1","-Cdebuginfo=1","--extern",f"nazo_state={lib}"]
            for dep in depdirs:
                cmd+=["-L","dependency="+dep]
            for flag in cfg:
                cmd+=["--cfg",flag]
            cmd += [str(HERE/(src_name+".rs")),"-o",str(exe)]
            subprocess.run(cmd,stdout=log,stderr=subprocess.STDOUT,check=True)
            sizes = stdout("size","-A",exe)
            text = int(next(line.split()[1] for line in sizes.splitlines() if line.startswith(".text ")))
            item = {"elf":str(exe),"sha256":sha(exe),"bytes":exe.stat().st_size,"text_bytes":text,"command":cmd}
            if src_name=="consumer":
                val = stdout(exe,"2")
                assert val == ("3" if name.endswith("ordinary") else "2")
                item["smoke"]=val
                if name.endswith("dynamic"):
                    assert stdout(exe,"64")=="64"
                    item["smoke_64"]="64"
            doc["elfs"][name]=item
    write_json(args.out/(args.arm+"-build.json"),doc)
    print(args.arm,revision,"built",len(doc["elfs"]),"release executables", flush=True)

def workloads():
    return [("replace",2),("delete",2),("delete",64),("replace",64)]

def sequence(op, arity):
    if arity==2:
        return [("baseline","dynamic"), ("candidate","dynamic"), ("candidate","static")]
    if op=="delete":
        return [("baseline","static"), ("baseline","dynamic"), ("candidate","dynamic"), ("candidate","static")]
    return [("baseline","dynamic"),("candidate","dynamic")]

def work_count(op,arity,observer):
    if observer=="latency": return 131072
    if observer=="allocation": return 8192
    if arity==64: return 131072
    if op in ("get","update"): return 4194304
    return 1048576

def make_plan(args):
    docs={arm:json.loads((args.out/(arm+"-build.json")).read_bytes()) for arm in ARMS}
    assert len({d["lock"] for d in docs.values()}) == 1
    assert all(d["consumer_driver"]==sha(HERE/"consumer.rs") and d["native_driver"]==sha(HERE/"native.rs") for d in docs.values())
    assert len({d["source"] for d in docs.values()})==2
    assert args.worker in os.sched_getaffinity(0) and args.watcher in os.sched_getaffinity(0) and args.worker!=args.watcher
    jobs=[]
    for op,arity in workloads():
        cell=f"{op}{arity}"
        for rep in range(1,7):
            observers=["throughput","latency","allocation"]
            if rep%2==0: observers.reverse()
            for observer in observers:
                arms=sequence(op,arity)
                if (rep+int(observer=="latency"))%2==0: arms.reverse()
                for arm,api in arms:
                    flavor="common-count" if observer=="allocation" else "common"
                    executable=docs[arm]["elfs"][flavor]
                    assert sha(executable["elf"])==executable["sha256"]
                    n=work_count(op,arity,observer)
                    id_=f"{cell}-{rep}-{observer}-{arm}-{api}"
                    jobs.append({"id":id_,"cell":cell,"op":op,"arity":arity,"round":rep,"observer":observer,"api":api,
                                 "arm":arm,"work":n,"elf_sha256":executable["sha256"],
                                 "command":["taskset","-c",str(args.worker),executable["elf"],op,str(arity),str(n),observer,api]})
    return {"stage":"21102","sources":docs,"driver_sha":sha(HERE/"panel.py"),"before_timing":True,
            "utc":datetime.datetime.now(datetime.timezone.utc).isoformat(),"platform":platform.uname()._asdict(),
            "cpu_info":Path("/proc/cpuinfo").read_text().splitlines()[:12],
            "cpu_quota":(Path("/sys/fs/cgroup/cpu.max").read_text().strip() if Path("/sys/fs/cgroup/cpu.max").exists() else "unavailable"),
            "guest_affinity":sorted(os.sched_getaffinity(0)),"worker_cpu":args.worker,"watcher_cpu":args.watcher,
            "control_lock":LOCK,"lock_scope":"complete matched observer block, each declared comparison adjacent",
            "preregistration":{
               "two_key_both":"candidate dynamic vs old dynamic: fewer actual alloc/op and simultaneous median throughput >1, CPU/op <1 for both operations",
               "screen":"flag each old/new throughput <0.95, CPU or sampled RSS/PSS >1.05, any P95/P99/P99.9 >1.10 for review; all unfavorable rounds retained",
               "del64":"old and new dynamic must each keep throughput above and CPU below their own same-ELF static-64 comparator; inspect old/new regression gates",
               "replace64":"review every material adverse old/new metric; no static rerun for this cell",
               "static2":"same-ELF strong existing API reference in candidate; dynamic need not outperform existing static API",
               "other":"preserve ordinary/static consumer .text identity; correctness and implementation complexity decided independently; keep old if overall requirements fail"},"physical_exclusivity":"unverified",
            "memory_kib":"same-process smaps_rollup RSS/PSS sampled externally at READY, about every 5ms, and DONE; throughput observer",
            "work":"single guest worker, 1024 live usize/u64 pairs on 16 RandomState shards; delete epoch refill outside timed windows",
            "timing":"actual process-clock and monotonic windows summed across epochs; raw exact-ns latency bins; allocation observer independent",
            "thresholds":{"throughput_min":0.95,"cpu_rss_pss_max":1.05,"tail_max":1.10},"jobs":jobs}

def rss(pid):
    fields={}
    for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
        k,_,v=line.partition(":")
        if k in ("Rss","Pss"): fields[k]=int(v.split()[0])
    assert fields.keys()=={"Rss","Pss"}
    return [fields["Rss"],fields["Pss"]]

def child(job):
    proc=subprocess.Popen(job["command"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,bufsize=0)
    watch=job["observer"]=="throughput"
    peaks=[]
    try:
        assert proc.stdout.readline()==b"ready\n"
        if watch: peaks.append(rss(proc.pid))
        proc.stdin.write(b"continue\n")
        end=time.monotonic()+180
        while not select.select([proc.stdout],[],[],0.005 if watch else 5)[0]:
            if watch: peaks.append(rss(proc.pid))
            if time.monotonic()>end: raise TimeoutError(job["id"])
        assert proc.stdout.readline()==b"done\n"
        if watch: peaks.append(rss(proc.pid))
        proc.stdin.write(b"continue\n")
        left,err=proc.communicate(timeout=40)
        assert proc.returncode == 0 and not err, (proc.returncode,err)
        out=json.loads(left)
        assert out["n"]==job["work"] and out["arity"]==job["arity"] and out["oracle_keys"]==1024
        assert sum(row[1] for row in out["bins"]) == (job["work"] if job["observer"]=="latency" else 0)
        return out | {"memory_samples":peaks}
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()

def measure(args):
    plan=make_plan(args)
    loc=args.out/"plan.json"
    write_json(loc,plan)
    digest=sha(loc)
    os.sched_setaffinity(0,{args.watcher})
    print("plan",digest,"jobs",len(plan["jobs"]),flush=True)
    with open(LOCK,"a") as lock,(args.out/"raw.jsonl").open("x") as raw:
        finished=0
        for _, run in groupby(plan["jobs"],key=lambda j:(j["cell"],j["round"],j["observer"])):
            block=list(run)
            assert len({j["work"] for j in block})==1
            assert len({(j["arm"],j["api"]) for j in block})==len(block)
            fcntl.flock(lock,fcntl.LOCK_EX)
            try:
                for job in block:
                    row=child(job)
                    print(json.dumps({"id":job["id"],"plan_sha256":digest,**row},separators=(",",":")),file=raw,flush=True)
            finally:
                fcntl.flock(lock,fcntl.LOCK_UN)
            finished+=len(block)
            if block[-1]["observer"]=="throughput": print(finished,block[-1]["id"],flush=True)

if __name__=="__main__":
    p=argparse.ArgumentParser()
    c=p.add_subparsers(dest="action",required=True)
    b=c.add_parser("build")
    for name in ("repo","build-root","out"): b.add_argument("--"+name,type=Path,required=True)
    b.add_argument("--sha",required=True)
    b.add_argument("--arm",choices=ARMS,required=True)
    m=c.add_parser("measure")
    m.add_argument("--out",type=Path,required=True)
    m.add_argument("--worker",type=int,default=0)
    m.add_argument("--watcher",type=int,default=2)
    a=p.parse_args()
    if a.action=="build": build(a)
    else: measure(a)
