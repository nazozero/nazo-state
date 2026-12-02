#!/usr/bin/env python3
"""Run fixed same-source sweep arms with independent allocation and timing receipts."""
from collections import defaultdict
import csv
import fcntl
import hashlib
import json
from pathlib import Path
import statistics
import subprocess

ROOT=Path("/work/sweep84")
OUT=ROOT/"out"
CASES=("none","stale","sparse","dense","dense_read")
ARMS=("baseline","tuple")
LOCK="/tmp/nazo-state-round5-timing.lock"
SOURCE="726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63"


def sha(path):
    with path.open("rb") as inp:
        return hashlib.file_digest(inp,"sha256").hexdigest()


def binary(arm,observer):
    return ROOT/f"target-{arm}-{observer}"/"release/sweep-probe"


def plan():
    with open("/work/atomic82/candidate.tar","rb") as original:
        assert subprocess.check_output(["git","get-tar-commit-id"],stdin=original,text=True).strip()==SOURCE
    elfs={f"{a}/{o}":sha(binary(a,o)) for a in ARMS for o in ("plain","allocator")}
    jobs=[]
    for observer,cases,count in [("plain",CASES,9),("allocator",CASES[:-1],3)]:
        for rep in range(1,count+1):
            for i,case in enumerate(cases):
                for arm in ARMS if (rep+i)%2 else reversed(ARMS):
                    jobs.append(dict(case=case,rep=rep,arm=arm,observer=observer,elf=elfs[f"{arm}/{observer}"],
                                     argv=["taskset","-c","4-8",str(binary(arm,observer)),case]))
    assert len(jobs)==114
    source_file_hashes={}
    for arm in ARMS:
        for f in ("src/store.rs","src/store/drop_order.rs","acceptance/sweep_probe.rs","Cargo.lock","acceptance/Cargo.lock"):
            source_file_hashes[f"{arm}/{f}"]=sha(ROOT/arm/f)
    return dict(source=SOURCE,jobs=jobs,elfs=elfs,source_file_hashes=source_file_hashes,
                source_ar_archive_sha=sha(Path("/work/atomic82/candidate.tar")), rust=subprocess.check_output(["rustc","-Vv"],text=True),
                cpuset=Path("/sys/fs/cgroup/cpuset.cpus.effective").read_text().strip(),
                cpu_max=Path("/sys/fs/cgroup/cpu.max").read_text().strip(), measured_cpus="4-8", controller_cpu=9)


def verify(job,r):
    assert r["case"]==job["case"] and r["observer"]==job["observer"] and r["verified_keys"]==r["keys"]==208192
    assert r["thread_cpu_ns"]>0 and r["wall_ns"]>0 and r["resources_before"]["pss_kib"]>0 and r["resources_after"]["pss_kib"]>0
    if job["case"]=="dense_read":
        assert r["read"]["samples"]==100000 and r["read"]["api_overlap_count"]>=4
    else:
        assert r["read"] is None
    if job["observer"]=="allocator":
        if job["case"] in ("none","stale"):
            assert r["allocations"]==[0,0,0,0,0]
        else:
            assert r["allocations"][0] and r["allocations"][1] and r["allocations"][3]
    else:
        assert r["allocations"]==[0,0,0,0,0]


def flat(row):
    skip={"argv","resources_after","resources_before","read","allocations"}
    f={k:v for k,v in row.items() if k not in skip}
    for phase in ("before","after"):
        f.update({phase+"_"+k:v for k,v in row["resources_"+phase].items()})
    if row["read"]:
        f.update({"read_"+k:v for k,v in row["read"].items()})
    columns=["alloc_calls","alloc_requested_bytes","realloc_calls","realloc_requested_bytes","free_calls"]
    f.update(dict(zip(columns,row["allocations"],strict=True)))
    f["alloc_total_requested_bytes"]=f["alloc_requested_bytes"]+f["realloc_requested_bytes"]
    if row["removed"]:
        f["ns_per_removed"]=f["thread_cpu_ns"]/row["removed"]
    return f


def write_csv(path,rows):
    names=list(dict.fromkeys(k for row in rows for k in row))
    with path.open("w",newline="") as out:
        w=csv.DictWriter(out,names)
        w.writeheader()
        w.writerows(rows)


def main():
    OUT.mkdir()
    rawdir=OUT/"raw"
    rawdir.mkdir()
    p=OUT/"plan.json"
    frozen=plan()
    p.write_text(json.dumps(frozen,indent=2)+"\n")
    stats_path=Path("/sys/fs/cgroup/cpu.stat")
    throttle=lambda: int(dict(x.split() for x in stats_path.read_text().splitlines())["nr_throttled"])
    rows=[]
    failures=[]
    with open(LOCK,"a") as lock,(OUT/"rounds.jsonl").open("x") as out:
        fcntl.flock(lock,fcntl.LOCK_EX)
        for j in frozen["jobs"]:
            name=f"{j['observer']}-{j['case']}-{j['rep']}-{j['arm']}"
            print(name,flush=True)
            q=rawdir/(name+".json")
            l=q.with_suffix(".log")
            before=throttle()
            with q.open("xb") as o,l.open("xb") as e:
                p0=subprocess.run(j["argv"],stdout=o,stderr=e,timeout=45)
            row=j|dict(id=name,raw_sha=sha(q),stderr_sha=sha(l),code=p0.returncode,nr_throttled_delta=throttle()-before)
            try:
                assert p0.returncode==0, l.read_text()[-300:]
                assert sha(binary(j["arm"],j["observer"]))==j["elf"]
                result=json.loads(q.read_text())
                verify(j,result)
                row.update(result)
                rows.append(flat(row))
            except Exception as error:
                row["error"]=repr(error)
                failures.append(row)
            print(json.dumps(row),file=out,flush=True)
    write_csv(OUT/"rounds.csv",rows)
    pairs=[]
    by=defaultdict(dict)
    for r in rows:
        by[(r["case"],r["observer"],r["arm"])][r["rep"]]=r
    common=["wall_ns","thread_cpu_ns","process_cpu_ns","before_pss_kib","after_pss_kib","after_vmhwm_kib",
            "after_rss_kib","alloc_total_requested_bytes","read_p95_ns","read_p99_ns","read_p999_ns","read_api_overlap_max_ns"]
    for observer,cases in [("plain",CASES),("allocator",CASES[:-1])]:
        for case in cases:
            a,b=(by[(case,observer,arm)] for arm in ARMS)
            reps=list(sorted(a.keys() & b.keys()))
            for metric in common:
                ratios=[(r,b[r][metric]/a[r][metric]) for r in reps if a[r].get(metric)]
                if ratios:
                    measured=[x for _,x in ratios]
                    pairs.append(dict(observer=observer,case=case,metric=metric,pairs=len(measured),
                        median=statistics.median(measured),low=min(measured),high=max(measured),
                        tuple_slower_or_larger=sum(v>1 for v in measured),
                        repeats=" ".join(f"{rep}:{x:.7f}" for rep,x in ratios)))
    write_csv(OUT/"pairs.csv",pairs)
    (OUT/"audit.json").write_text(json.dumps(dict(plan_sha256=sha(p),processes=len(rows),failures=failures,
        cgroup_throttles=sum(r["nr_throttled_delta"] for r in rows),elfs=frozen["elfs"]),indent=2)+"\n")
    print("complete",len(rows),"failures",len(failures))


if __name__=="__main__":
    main()
