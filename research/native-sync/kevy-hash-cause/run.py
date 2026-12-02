#!/usr/bin/env python3
"""Freeze, execute and compact the isolated Memory hash comparison."""
from collections import defaultdict
import hashlib
import json
import os
from pathlib import Path
import resource
import statistics
import subprocess
import sys
import time

root=Path(__file__).resolve().parent
out=root/"measure"
source=root/"source"
stock=Path("/eng/final1-accept")
clone=root/"study-accept"
observer=root/"count-accept"
cpus="10,12,14,16,18"
sys.path.insert(0,str(source/"bench"))
import verify

def sha(path):
    with Path(path).open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def emit(path,value):
    path.write_text(json.dumps(value,indent=2,allow_nan=False)+"\n")


def frozen():
    rows=[]
    arms=("nazo","official","dispatch","random")
    all_cases=(
        ("hit65k","read",65536),("miss65k","miss",65536),
        ("hit8k","read",8192),("mixed65k","mixed20",65536),
    )
    phases=(
        ("throughput",1048576,all_cases,arms,3,256,False),
        ("latency",262144,all_cases[:2],arms,3,256,False),
        ("throughput",16384,all_cases,arms[2:],1,256,True),
        ("throughput",16384,all_cases[:2],arms[2:],1,1,True),
    )
    for phase,ops,cases,used,reps,shards,diagnostic in phases:
        for cell,work,keys in cases:
            for rep in range(reps):
                offset=(rep+(phase=="latency"))%len(used)
                for arm in used[offset:]+used[:offset]:
                    name=f'{cell}-{phase}-r{rep}-{arm}' if not diagnostic else f'{cell}-count-{shards}-{arm}'
                    engine="nazo" if arm=="nazo" else "kevy"
                    binary=observer if diagnostic else stock if arm in arms[:2] else clone
                    mode="random" if arm=="random" else "dispatch"
                    seed=0x860CA050+rep
                    args=["taskset","-c",cpus,str(binary),"--engine",engine,"--mode","memory",
                          "--workload",work,"--threads","4","--keys",str(keys),"--shards",str(shards),
                          "--payload","64","--pass",phase,"--seconds","0.001","--warmup","0.001",
                          "--fixed-batches",str(ops//4),"--fixed-warmup-batches","8192",
                          "--seed",str(seed),"--directory",str(out/"raw"/name/"data")]
                    rows.append(dict(id=name,cell=cell,arm=arm,seed=seed,rep=rep,diagnostic=diagnostic,
                                     suite="embedded-memory-hash-study",engine=engine,work=work,
                                     durability="memory",workers=4,payload=64,pipeline=1,io_threads=1,
                                     pass_name=phase,seconds=.001,warmup=.001,keys=keys,shards=shards,
                                     ops=ops,hashed_mode=mode,argv=args))
    ky=Path("/usr/local/cargo/registry")
    registry=ky/"src/index.crates.io-1949cf8c6b5b557f"
    cache=ky/"cache/index.crates.io-1949cf8c6b5b557f"
    official={str(path.relative_to(registry)):sha(path) for path in (
        registry/"kevy-embedded-7.0.0/src/shard.rs",registry/"kevy-embedded-7.0.0/src/ops.rs",
        registry/"kevy-embedded-7.0.0/src/store.rs",registry/"kevy-store-7.0.0/src/seg_map.rs",
        registry/"kevy-store-7.0.0/src/string.rs",registry/"kevy-store-7.0.0/src/keyspace_map.rs",registry/"kevy-map-7.0.0/src/map_keyed.rs",
        registry/"kevy-hash-7.0.0/src/lib.rs")}
    receipt=dict(prepare_at=(root/"prepared-at.txt").read_text().strip(),scope_sha256=sha(root/"PLAN.md"),
                 executable={str(p):sha(p) for p in (stock,clone,observer)},
                 cpus=cpus, official_files=official,
                 official_crates={n:sha(cache/f"kevy-{n}-7.0.0.crate") for n in ("hash","embedded")},
                 sources={str(p.relative_to(root)):sha(p) for p in (
                     source/"src/store.rs",source/"Cargo.lock",source/"bench/Cargo.lock",
                     source/"bench/Cargo.toml",source/"bench/verify.py",root/"kevy-hash/src/lib.rs",
                     root/"kevy-hash/Cargo.toml",root/"run.py",root/"prepare.py",
                     *sorted((source/"bench/closed").glob("*.rs")))},
                 stock_bench_lock=sha(Path("/eng/final1/bench/Cargo.lock")),
                 rustc=subprocess.check_output(["rustc","-Vv"],text=True),
                 fs=subprocess.check_output(["findmnt","-T",str(root),"-n","-o","FSTYPE"],text=True).strip(),
                 machine=dict(uname=list(os.uname()),cgroup=Path("/sys/fs/cgroup/cpu.max").read_text().strip(),
                              effective_cpuset=Path("/sys/fs/cgroup/cpuset.cpus.effective").read_text().strip()),
                 rows=rows)
    return receipt


def records(plan):
    data=[]
    with (out/"rounds.jsonl").open("x") as ledger:
        for row in plan["rows"]:
            path=out/"raw"/row["id"]
            path.mkdir(parents=True)
            cmd=row["argv"]
            binary=Path(cmd[3])
            r={k:v for k,v in row.items() if k!="argv"}
            try:
                assert sha(binary)==plan["executable"][str(binary)]
                env=dict(os.environ,KEVY_HASH_STUDY=row["hashed_mode"])
                assert "LD_PRELOAD" not in env
                a=resource.getrusage(resource.RUSAGE_CHILDREN)
                begin=time.monotonic_ns()
                with (path/"stdout").open("xb") as stdout,(path/"stderr").open("xb") as stderr:
                    child=subprocess.run(cmd,env=env,stdout=stdout,stderr=stderr,timeout=120)
                elapsed=time.monotonic_ns()-begin
                b=resource.getrusage(resource.RUSAGE_CHILDREN)
                assert child.returncode==0,(child.returncode,(path/"stderr").read_text()[-400:])
                raw=json.loads((path/"stdout").read_text())
                check=verify.check_output(row,[raw],5)
                assert not check["errors"],check
                m=raw["result"]["measurement"]
                assert m["operations"]==row["ops"]
                if not row["diagnostic"]:
                    assert m["elapsed_seconds"]==max(w["elapsed_seconds"] for w in m["workers"])>.001
                assert m["errors"]==0 and raw["result"]["oracle"]["passed"]
                assert len(m["workers"])==4 and all(w["operations"]==row["ops"]//4 for w in m["workers"])
                m_out={k:m[k] for k in (
                    "operations","read_operations","write_operations","elapsed_seconds","total_mean_cpu_cores",
                    "client_cpu_ns","worker_cpu_ns","process_cpu_wall_window_ns")}
                r.update(status="recorded",metrics=check["metrics"],count_base=m_out,qualifiers=check["blockers"],
                         full_oracle=raw["result"]["oracle"],raw_sha256=sha(path/"stdout"),
                         stderr_sha256=sha(path/"stderr"),lifecycle_wall_ns=elapsed,
                         lifecycle_cpu_ns=round((b.ru_utime+b.ru_stime-a.ru_utime-a.ru_stime)*1e9))
                if row["diagnostic"]:
                    stderr=(path/"stderr").read_text().splitlines()
                    count=[ln for ln in stderr if ln.startswith("KEVY_HASH_CALLS ")]
                    proof=[ln for ln in stderr if ln.startswith("KEVY_HASH_IDENTITY ")]
                    assert len(count)==len(proof)==1
                    n=int(count[0].split()[1])
                    verified=int(proof[0].split()[1])
                    assert verified==2*row["keys"] and n>0
                    r["hash_counts"]=dict(reached=n,per_api_op=n/row["ops"],salt_verified_actual_keys=verified)
            except (AssertionError,KeyError,ValueError,OSError,subprocess.TimeoutExpired) as e:
                r.update(status="failed",failure=repr(e))
            ledger.write(json.dumps(r,separators=(",",":"),allow_nan=False)+"\n")
            ledger.flush()
            print(row["id"],r["status"],r.get("failure",""),flush=True)
            data.append(r)
    assert all(x["status"]=="recorded" for x in data)
    return data


def summarize(plan,data):
    groups=defaultdict(dict)
    metrics=defaultdict(list)
    for row in data:
        if row["diagnostic"]:
            continue
        rep=row.get("rep",int(row["id"].split("-")[-2][1:]))
        groups[row["cell"],row["pass_name"],rep][row["arm"]]=row["metrics"]
    for (cell,phase,rep),group in groups.items():
        fields=("throughput","cpu_ns_per_op","rss_kib","pss_kib") if phase=="throughput" else (
            "p95_ns","p99_ns","p999_ns")
        for k in fields:
            for arm,m in group.items():
                v=m.get(k)
                if v is not None:
                    metrics[cell,arm,k].append(v)
            for arm,ref in (("official","nazo"),("dispatch","official"),("random","dispatch"),("random","nazo")):
                v,b=group[arm].get(k),group[ref].get(k)
                if v is not None and b:
                    metrics[cell,f"{arm}/{ref}",k].append(v/b)
    summary=defaultdict(lambda:defaultdict(dict))
    for (cell,arm,k),vals in metrics.items():
        summary[cell][arm][k]=dict(median=statistics.median(vals),min=min(vals),max=max(vals),rounds=vals)
    p={k:v for k,v in plan.items() if k!="rows"}
    p.update(plan_sha256=sha(out/"plan.json"),rounds_sha256=sha(out/"rounds.jsonl"),count=len(data))
    emit(out/"summary.json",dict(receipt=p,summary=summary))


if __name__=="__main__":
    out.mkdir()
    plan=frozen()
    emit(out/"plan.json",plan)
    summarize(plan,records(plan))

