#!/usr/bin/env python3
"""Paired use of the exact S3 observer, the optional witness path and E Bulk."""
from collections import defaultdict
import fcntl
import hashlib
import json
import os
from pathlib import Path
import resource
import statistics
import subprocess
import time

root=Path(__file__).resolve().parent
exe=root/"build/release/parallel-batched-bench"
source=root/"source"
out=root/"panel"
cpus="10,12,14,16,18"
cases=(
    ("four4k",4,4096,"changing_write",256),
    ("four64-mixed",4,64,"mixed20",512),
    ("four4k-mixed",4,4096,"mixed20",512),
    ("one64",1,64,"changing_write",512),
)
modes=("plain-vec","plain-bulk","v2-vec","v2-bulk","kevy")
kr=Path("/usr/local/cargo/registry/cache/index.crates.io-1949cf8c6b5b557f")


def sha(path):
    with Path(path).open("rb") as f:
        return hashlib.file_digest(f,"sha256").hexdigest()


def save(path,x):
    path.write_text(json.dumps(x,indent=2,allow_nan=False)+"\n")


def plan():
    rows=[]
    for cell,workers,payload,work,base_quota in cases:
        for rep in range(3):
            phases=("throughput","latency") if rep%2==0 else ("latency","throughput")
            for phase in phases:
                quota=1280 if work=="mixed20" and phase=="latency" else base_quota
                start=(rep+(phase=="latency")) % len(modes)
                for arm in modes[start:]+modes[:start]:
                    engine="nazo" if arm.startswith("plain") else "nazo_parallel" if arm.startswith("v2") else "kevy"
                    name=f"{cell}-{phase}-r{rep}-{arm}"
                    seed=0xE86BA000+rep
                    args=["taskset","-c",cpus,str(exe),"--engine",engine,"--threads",str(workers),
                          "--payload",str(payload),"--work",work,"--pass",phase,"--operations",str(quota),
                          "--keys","128","--seed",str(seed),"--shards","256",
                          "--directory",str(out/"raw"/name/"db"),"--stop-mode","fixed","--cpus","10,12,14,16"]
                    rows.append(dict(id=name,cell=cell,rep=rep,phase=phase,workers=workers,payload=payload,work=work,
                                     quota=quota,seed=seed,arm=arm,engine=engine,argv=args,
                                     codec="bulk" if arm.endswith("-bulk") else "vec"))
    sl=["Cargo.lock","src/durable.rs","src/journal.rs","src/partitioned_commit.rs","src/parallel_journal.rs",
        "research/parallel-batched/main.rs","research/parallel-batched/e-bulk.rs",
        "research/parallel-batched/Cargo.lock","research/parallel-batched/Cargo.toml"]
    return dict(head=(root/"source-commit.txt").read_text().strip(),
                e="df5065c3cd282325ce9e668874f7d1ce2fae7d2b",
                e_original_sha256=sha(root/"e-original.rs"),prepare_sha256=sha(root/"prepare.py"),
                archive_sha256=sha(root/"base.tar"),scope_sha256=sha(root/"PLAN.md"),
                scope_frozen_at=(root/"prepared-at.txt").read_text().strip(),
                runner_sha256=sha(__file__),elf_sha256=sha(exe),cpus=cpus,
                official_kevy_sha256=sha(kr/"kevy-embedded-7.0.0.crate"),
                rustc=subprocess.check_output(["rustc","-Vv"],text=True),
                fs=subprocess.check_output(["findmnt","-T",str(root),"-n","-o","FSTYPE"],text=True).strip(),
                machine=dict(uname=list(os.uname()),quota=Path("/sys/fs/cgroup/cpu.max").read_text().strip(),
                             cpuset=Path("/sys/fs/cgroup/cpuset.cpus.effective").read_text().strip()),
                sources={f:sha(source/f) for f in sl},rows=rows)


def execute(p):
    results=[]
    expected=p["elf_sha256"]
    with (out/"rounds.jsonl").open("x") as ledger, Path("/tmp/nazo-byte-witness-timing.lock").open("a") as gate:
        for row in p["rows"]:
            path=out/"raw"/row["id"]
            path.mkdir(parents=True)
            r={k:v for k,v in row.items() if k!="argv"}
            fcntl.flock(gate,fcntl.LOCK_EX)
            try:
                assert sha(exe)==expected
                env=dict(os.environ,NAZO_STUDY_CODEC=row["codec"])
                assert "LD_PRELOAD" not in env
                cpu0=resource.getrusage(resource.RUSAGE_CHILDREN)
                time0=time.monotonic_ns()
                with (path/"stdout").open("xb") as stdout,(path/"stderr").open("xb") as stderr:
                    c=subprocess.run(row["argv"],env=env,stdout=stdout,stderr=stderr,timeout=120)
                elapsed=time.monotonic_ns()-time0
                cpu1=resource.getrusage(resource.RUSAGE_CHILDREN)
                assert c.returncode==0,(c.returncode,(path/"stderr").read_text()[-250:])
                m=json.loads((path/"stdout").read_text())
                assert m["data_valid"] and m["oracle"]["clean_reopen"]
                assert m["oracle"]["live_full_payload_keys"]==m["oracle"]["recovered_full_payload_keys"]==128
                assert m["operations"]==row["workers"]*row["quota"]
                cfg=m["config"]
                assert cfg["stop_mode"]=="fixed" and cfg["engine"]==row["engine"] and cfg["pass"]==row["phase"]
                assert cfg["payload"]==row["payload"] and cfg["work"]==row["work"] and cfg["seed"]==row["seed"]
                assert sum(v["operations"] for v in m["roles"].values())==m["operations"]
                totals={role:dict(operations=v["operations"],
                        **{k:{q:v[k][q] for q in ("samples","p95_ns","p99_ns","p999_ns")}
                           for k in ("api","request")}) for role,v in m["roles"].items()}
                if row["phase"]=="latency":
                    assert all(v["api"]["samples"]==v["operations"] for v in totals.values())
                else:
                    assert not any(v["api"]["samples"] for v in totals.values())
                r.update(status="recorded",ops_s=m["ops_s"],cpu_ns_op=m["cpu_ns_op"],
                         rss_kib=m["sampled_peak"]["rss_kib"],pss_kib=m["sampled_peak"]["pss_kib"],
                         operations=m["operations"],roles=totals,oracle=m["oracle"],lifecycle=m["lifecycle"],
                         lifecycle_wall_ns=elapsed,
                         lifecycle_cpu_ns=round((cpu1.ru_stime+cpu1.ru_utime-cpu0.ru_stime-cpu0.ru_utime)*1e9),
                         drain_fraction=m["drain_tail_fraction"],
                         stdout_sha256=sha(path/"stdout"),stderr_sha256=sha(path/"stderr"))
            except (AssertionError,ValueError,KeyError,OSError,subprocess.TimeoutExpired) as exc:
                r.update(status="failed",error=repr(exc))
            finally:
                fcntl.flock(gate,fcntl.LOCK_UN)
            ledger.write(json.dumps(r,separators=(",",":"),allow_nan=False)+"\n")
            ledger.flush()
            print(r["id"],r["status"],r.get("error",""),flush=True)
            results.append(r)
    assert len(results)==len(p["rows"]) and all(x["status"]=="recorded" for x in results)
    assert p["sources"]=={name:sha(source/name) for name in p["sources"]}
    return results


def summarize(p,rs):
    stats=defaultdict(list)
    pairs=defaultdict(dict)

    def fields(r):
        if r["phase"]=="throughput":
            return {k:r[k] for k in ("ops_s","cpu_ns_op","rss_kib","pss_kib","lifecycle_wall_ns","lifecycle_cpu_ns")} | r["lifecycle"]
        out={}
        for role in ("read","write"):
            for k in ("p95_ns","p99_ns","p999_ns"):
                out[f"{role}_{k}"]=r["roles"][role]["api"][k]
        return out

    comp=(("v2-bulk","v2-vec"),("plain-bulk","plain-vec"),
          ("v2-vec","kevy"),("v2-bulk","kevy"),("v2-bulk","plain-vec"),("v2-bulk","plain-bulk"))
    for r in rs:
        f=fields(r)
        pairs[r["cell"],r["rep"],r["phase"]][r["arm"]]=f
        for k,v in f.items():
            if v is not None:
                stats[r["cell"],r["arm"],k].append(v)
    for (cell,rep,phase),g in pairs.items():
        for a,b in comp:
            for k,v in g[a].items():
                den=g[b][k]
                if v is not None and den:
                    stats[cell,f"{a}/{b}",k].append(v/den)

    table=defaultdict(lambda:defaultdict(dict))
    for (c,a,k),vs in stats.items():
        table[c][a][k]=dict(median=statistics.median(vs),min=min(vs),max=max(vs),rounds=vs)
    p={k:v for k,v in p.items() if k!="rows"}
    p.update(runs=len(rs),plan_sha256=sha(out/"plan.json"),rounds_sha256=sha(out/"rounds.jsonl"))
    save(out/"summary.json",dict(receipt=p,summary=table))


if __name__=="__main__":
    out.mkdir()
    p=plan()
    save(out/"plan.json",p)
    summarize(p,execute(p))

