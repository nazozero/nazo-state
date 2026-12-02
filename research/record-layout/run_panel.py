#!/usr/bin/env python3
"""Frozen native public-API comparisons for type representation and deadline ablation."""
import argparse
from collections import defaultdict
import csv
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import signal
import statistics
import subprocess
import sys

HERE = Path("/work/layout84")
BASE = HERE/"base-target/release/acceptance-closed"
BOXED = HERE/"boxed-target/release/acceptance-closed"
OUT = HERE/"panel"
LOCK = "/tmp/nazo-state-round5-timing.lock"
SHA = "726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63"
DEADLINE = "boxed_deadline"
ARMS = {"nazo": (BASE,"nazo","vec"), DEADLINE: (BOXED,"nazo","vec"), "inline": (BASE,"nazo","inline"),
        "boxed_value": (BASE,"nazo","boxed"), "kevy": (BASE,"kevy","vec")}
STANDARD = ("nazo",DEADLINE,"inline","kevy")
CELLS = (
    ("hit208k_w1",208192,1,64,"read",1200000,(*STANDARD,"boxed_value")),
    ("hit208k_w4",208192,4,64,"read",300000,STANDARD),
    ("mixed208k_w4",208192,4,64,"mixed20",300000,STANDARD),
    ("ttl208k_w4",208192,4,64,"ttl_read",300000,("nazo",DEADLINE,"kevy")),
    ("hit240k_w1",240000,1,64,"read",1200000,STANDARD),
    ("tx2_8k_w1",8192,1,1,"tx2",400000,("nazo",DEADLINE,"kevy")),
)


def sha(path):
    with path.open("rb") as inp:
        return hashlib.file_digest(inp, "sha256").hexdigest()


def output(*argv):
    return subprocess.check_output(argv,text=True).strip()


def make_plan():
    with open("/work/atomic82/candidate.tar","rb") as archive:
        assert subprocess.check_output(["git","get-tar-commit-id"],stdin=archive,text=True).strip()==SHA
    crate=list(Path("/usr/local/cargo/registry/cache").glob("*/kevy-embedded-7.0.0.crate"))
    assert len(crate)==1 and sha(crate[0])=="577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4"
    assert (HERE/"baseline/acceptance/Cargo.lock").read_bytes()==(HERE/"boxed/acceptance/Cargo.lock").read_bytes()
    jobs=[]
    for label,n,workers,shards,work,fixed,arms in CELLS:
        for rep in range(1,6):
            modes=["throughput","latency"] if rep%2 else ["latency","throughput"]
            for i,mode in enumerate(modes):
                k=(rep+i-1)%len(arms)
                order=arms[k:]+arms[:k]
                if rep%2==0:
                    order=order[::-1]
                for arm in order:
                    exe,engine,value=ARMS[arm]
                    cmd=["taskset","-c","4-8",str(exe),"--engine",engine,"--mode","memory","--pass",mode,
                         "--workload",work,"--keys",str(n),"--payload","64","--threads",str(workers),"--shards",str(shards),
                         "--fixed-batches",str(fixed),"--fixed-warmup-batches","16384","--warmup","0.001","--seconds","0.001",
                         "--maintenance-ms","30000","--ttl-ms","3600000","--seed",str(0x845200+rep),
                         "--directory",str(HERE/"run-data")]
                    jobs.append(dict(id=f"{label}-{rep}-{mode}-{arm}",cell=label,arm=arm,rep=rep,mode=mode,
                                     workers=workers,keys=n,shards=shards,work=work,fixed=fixed,
                                     exe_sha256=sha(exe),argv=cmd,env={"LAYOUT_VALUE":value}))
    assert len(jobs)==230
    inputs={}
    for dir in ("baseline","boxed"):
        for f in ("src/store.rs","src/store/batch.rs","src/durable.rs","Cargo.lock","acceptance/Cargo.lock",
                  "acceptance/closed/main.rs","acceptance/closed/typed_bytes.rs","acceptance/closed/engines.rs"):
            inputs[f"{dir}/{f}"]=sha(HERE/dir/f)
    return dict(version="record-layout-native-1",jobs=jobs,source=SHA,original_archive_sha256=sha(Path("/work/atomic82/candidate.tar")),
                kevy_release="7.0.0",kevy_release_commit="e756b61f68c90f889757914eed4ebe608e1ea0dd",
                kevy_crate_sha256=sha(crate[0]),elf_sha256={"baseline":sha(BASE),"boxed_deadline":sha(BOXED)},
                source_file_hashes=inputs,bench_scripts={f:sha(HERE/f) for f in ("run_panel.py","patch_type_driver.py","typed_bytes.rs","patch_boxed_deadline.py")},
                environment=dict(kernel=output("uname","-a"),rust=output("rustc","-Vv"),
                                 cpu_budget="guest logical CPUs 4-8",controller_cpu=9,
                                 cpu_max=Path("/sys/fs/cgroup/cpu.max").read_text().strip(),
                                 cpuset=Path("/sys/fs/cgroup/cpuset.cpus.effective").read_text().strip(),
                                 physical_exclusivity="unverified"))


def verified(j, raw):
    from verify import histogram, combine
    c=raw["config"]
    r=raw["result"]
    m=r["measurement"]
    assert c["workload"]==j["work"] and c["keys"]==j["keys"] and c["shards"]==j["shards"] and c["threads"]==j["workers"]
    assert m["operations"]==j["workers"]*j["fixed"]
    assert r["warmup"]["operations"]==j["workers"]*16384
    assert m["errors"]==r["warmup"]["errors"]==0 and r["oracle"]["passed"] and r["oracle"]["verified_keys"]==j["keys"]
    assert m["elapsed_seconds"]>0.001 and m["client_cpu_ns"]>0 and m["maintenance_calls"]==0 and m["server_cpu_ns"] is None
    stage={"startup":raw["process_start"],"driver":raw["data_only"],"prefilled":r["populated_client"],
           "before":m["client_before"],"after":m["client_after"],"peak":m["client_sampled_peak"]}
    assert all(x["rss_kib"]>0 and x["pss_kib"]>0 for x in stage.values())
    names=("latency","read_latency","write_latency")
    groups=[m[key+"_hdr"]["recorded_buckets"] for key in names]
    assert combine(groups[1:])==groups[0]
    row={k:j[k] for k in ("id","cell","arm","rep","mode","exe_sha256")}
    row.update(operations=m["operations"],ops_s=m["operations_per_second"],cpu_ns_op=m["total_cpu_ns_per_operation"],
               observed_cpu_ns=m["client_cpu_ns"],ops_wall_s=m["elapsed_seconds"],verified_keys=r["oracle"]["verified_keys"])
    for k,s in stage.items():
        for metric in ("rss_kib","pss_kib"):
            row[k+"_"+metric]=s[metric]
    for idx,key in enumerate(names):
        l=m[key]
        histogram(l,groups[idx])
        samples=l["samples"]
        if j["mode"]=="latency" and (idx==0 or samples):
            assert samples>=100000
        if j["mode"]=="throughput":
            assert samples==0
        prefix=("","read_","write_")[idx]
        for attr in ("samples","p95_ns","p99_ns","p999_ns"):
            row[prefix+attr]=l[attr]
    return row


def collect():
    OUT.mkdir()
    rawdir=OUT/"raw"
    rawdir.mkdir()
    plan=make_plan()
    p=OUT/"plan.json"
    p.write_text(json.dumps(plan,indent=2)+"\n")
    print("plan",sha(p),flush=True)
    with open(LOCK,"a") as lock,(OUT/"round-index.jsonl").open("x") as saved:
        fcntl.flock(lock,fcntl.LOCK_EX)
        try:
            for j in plan["jobs"]:
                print(j["id"],flush=True)
                stdout=rawdir/(j["id"]+".json")
                stderr=stdout.with_suffix(".log")
                row=dict(id=j["id"],cpu_stat_before=Path("/sys/fs/cgroup/cpu.stat").read_text())
                try:
                    expected=j["exe_sha256"]
                    assert sha(Path(j["argv"][3]))==expected
                    with stdout.open("xb") as o,stderr.open("xb") as e:
                        with subprocess.Popen(j["argv"],env=dict(os.environ,**j["env"]),stdout=o,stderr=e,start_new_session=True) as child:
                            try:
                                row["exit"]=child.wait(timeout=90)
                            except BaseException:
                                os.killpg(child.pid,signal.SIGKILL)
                                child.wait()
                                raise
                    assert row["exit"]==0,stderr.read_text()[-400:]
                    verified(j,json.loads(stdout.read_text()))
                    row["ok"]=True
                except Exception as e:
                    row["ok"]=False
                    row["error"]=repr(e)
                finally:
                    print(json.dumps(row|dict(stdout_sha256=sha(stdout),stderr_sha256=sha(stderr),
                       cpu_stat_after=Path("/sys/fs/cgroup/cpu.stat").read_text())),file=saved,flush=True)
        finally:
            fcntl.flock(lock,fcntl.LOCK_UN)


def write_csv(name,rows):
    columns=list(dict.fromkeys(k for row in rows for k in row))
    with (OUT/name).open("w",newline="") as dest:
        w=csv.DictWriter(dest,columns)
        w.writeheader()
        w.writerows(rows)


def summarize(complete):
    plan_file=OUT/"plan.json"
    plan=json.loads(plan_file.read_text())
    index=[json.loads(line) for line in (OUT/"round-index.jsonl").read_text().splitlines()]
    if complete:
        assert len(index)==len(plan["jobs"])
    rows=[]
    failures=[]
    for j,rec in zip(plan["jobs"],index):
        assert rec["id"]==j["id"]
        raw=OUT/"raw"/(rec["id"]+".json")
        assert sha(raw)==rec["stdout_sha256"] and sha(raw.with_suffix(".log"))==rec["stderr_sha256"]
        if not rec["ok"]:
            failures.append(rec)
            continue
        rows.append(verified(j,json.loads(raw.read_text()))|{"raw_sha256":rec["stdout_sha256"]})
    write_csv("rounds.csv",rows)
    attrs=["ops_s","cpu_ns_op","peak_rss_kib","peak_pss_kib","prefilled_rss_kib","prefilled_pss_kib",
           "p95_ns","p99_ns","p999_ns","read_p95_ns","read_p99_ns","read_p999_ns",
           "write_p95_ns","write_p99_ns","write_p999_ns"]
    keys=defaultdict(list)
    for row in rows:
        keys[(row["cell"],row["mode"],row["arm"])].append(row)
    medians=[]
    pairs=[]
    for (cell,mode,arm), group in keys.items():
        med=dict(cell=cell,mode=mode,arm=arm,processes=len(group))
        for attr in attrs:
            v=[r[attr] for r in group if r[attr] is not None]
            if v:
                med[attr]=statistics.median(v)
        medians.append(med)
        if arm in ("inline","boxed_value",DEADLINE,"kevy"):
            refs=["nazo"]+([] if arm=="kevy" else ["kevy"])
            for ref in refs:
                matched={q["rep"]:q for q in keys[(cell,mode,ref)]}
                for attr in attrs:
                    ratio=[(q["rep"],q[attr]/matched[q["rep"]][attr]) for q in group if q["rep"] in matched and q[attr] is not None
                           and matched[q["rep"]][attr]]
                    if ratio:
                        vals=[v for _,v in ratio]
                        pairs.append(dict(cell=cell,mode=mode,arm=arm,reference=ref,metric=attr,n=len(vals),
                                          median=statistics.median(vals),low=min(vals),high=max(vals),
                                          adverse=sum(v<1 if attr=="ops_s" else v>1 for v in vals),
                                          by_rep=" ".join(f"{rep}:{v:.9f}" for rep,v in ratio)))
    write_csv("medians.csv",medians)
    write_csv("paired.csv",pairs)
    if complete:
        stat=lambda row,key:dict(l.split() for l in row[key].splitlines())
        throttled=sum(int(stat(r,"cpu_stat_after")["nr_throttled"])-int(stat(r,"cpu_stat_before")["nr_throttled"]) for r in index)
        audit={k:v for k,v in plan.items() if k!="jobs"}
        audit.update(plan_sha256=sha(plan_file),successful=len(rows),failures=failures,cgroup_throttle_delta=throttled)
        (OUT/"audit.json").write_text(json.dumps(audit,indent=2)+"\n")
        (OUT/"plan.json.gz").write_bytes(gzip.compress(plan_file.read_bytes(),mtime=0))
    print("rows",len(rows),"failures",len(failures))
    for r in failures:
        print(r["id"],r["error"])


if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("task",choices=["collect","summarize"])
    p.add_argument("--complete",action="store_true")
    args=p.parse_args()
    sys.path.insert(0,"/work/layout84/baseline/acceptance")
    if args.task=="collect":
        collect()
    else:
        summarize(args.complete)
