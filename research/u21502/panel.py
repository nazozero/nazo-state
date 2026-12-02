"""U 21502 predeclared measurement panel. Inputs are the immutable author ELF archive."""
import csv
import hashlib
import itertools
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time

RELEASE_SHA = "bf48e30c43d89aea28f6ad50bdc821da80b7572c9f6fe055e1ffc953f089c6f6"
CI_SHA = "e0db096df93ce4f03404d4d471fefee1f145db15e5e536ec85ea98fc64c1ac6e"
author = Path(sys.argv[1]).resolve()
archive, ci = map(Path, sys.argv[2:4])
out = Path(sys.argv[4]).resolve()
out.mkdir(parents=True, exist_ok=False)
root = author / "research/write-contract/results"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save(name, value):
    (out / name).write_text(json.dumps(value, indent=2) + "\n")


def command(*args):
    return subprocess.check_output(args, text=True).strip()


assert sha(archive) == RELEASE_SHA and sha(ci) == CI_SHA
import zipfile
with zipfile.ZipFile(ci) as ci_zip:
    assert ci_zip.testzip() is None
    ci_files = {p: hashlib.sha256(ci_zip.read(p)).hexdigest() for p in ci_zip.namelist() if not p.endswith("/")}
with tarfile.open(archive, "r:gz") as ar:
    hashes = {}
    files = {}
    for member in ar:
        if not member.isfile():
            continue
        data = ar.extractfile(member).read()
        name = member.name.removeprefix("./")
        hashes[name] = hashlib.sha256(data).hexdigest()
        if data.startswith(b"\x7fELF"):
            fname = out.parent / ("u-probe-" + hashes[name])
            fname.write_bytes(data)
            fname.chmod(0o700)
            files[hashes[name]] = str(fname)
assert len(files) == 4
src = json.loads((root / "measured-source.json").read_text())
for path, v in src["files"].items():
    assert hashes[path] == v["sha256"], path
ident = json.loads((root / "baseline.identity.json").read_text())["binaries"]
main, candidate = [ident[k]["sha256"] for k in ("main","candidate")]
assert main in files and candidate in files and main != candidate
frozen_cpus = sorted(os.sched_getaffinity(0))
save("identity.json", dict(archive_sha256=sha(archive), ci_archive_sha256=sha(ci), ci_members=ci_files,
    archive_members=hashes, measured_ELFs=list(files), main=main, candidate=candidate,
    host=platform.node(), kernel=platform.release(), cpus=frozen_cpus,
    cpu=command("lscpu"), mount=command("findmnt","-no","SOURCE,FSTYPE,OPTIONS","-T",str(out)),
    cgroup={p:Path(p).read_text() for p in ("/sys/fs/cgroup/cpu.max","/sys/fs/cgroup/cpu.stat") if Path(p).is_file()}))
# Each group is a same-host comparison. Baseline and all-mode candidate are measured
# with their archived binaries; the B2 label uses the exact B1 file, not a rebuild.
rows = []
def row(group, rep, arm, binary, mode, obs, threads, size, ops):
    rows.append(dict(id=f"{group}-{rep}-{arm}-{obs}", group=group, rep=rep, arm=arm, binary=binary,
        mode=mode, pass_name=obs, threads=threads, size=size, ops=ops, seed=21502000+rep))
for rep, order in enumerate(itertools.permutations(("A","B1","B2"))):
    for arm in order:
        row("memory",rep,arm,main if arm=="A" else candidate,"memory","throughput",4,4096,262144)
for rep in range(6):
    for threads in ((1,4) if rep%2==0 else (4,1)):
        for arm in (("A","B1") if rep%2==0 else ("B1","A")):
            row(f"sync{threads}",rep,arm,main if arm=="A" else candidate,"sync","latency",threads,64,102400)
for rep in range(6):
    for obs in (("throughput","latency") if rep%2==0 else ("latency","throughput")):
        row("write",rep,"B1",candidate,"write",obs,4,4096,102400)
row("allocation",0,"B1",candidate,"write","alloc",4,4096,4096)
row("syscalls",0,"B1",candidate,"write","trace",4,4096,4096)
if sys.argv[5:] == ["memory-long"]:
    rows.clear()
    for rep in range(6):
        for arm in (("A","B1") if rep%2==0 else ("B1","A")):
            row("memory-long",rep,arm,main if arm=="A" else candidate,"memory","throughput",4,4096,1048576)
elif sys.argv[5:]:
    raise ValueError("unknown group")
save("plan.json",rows)
for r in rows:
    with tempfile.TemporaryDirectory(dir=out.parent, prefix="u21502-run-") as temp:
        db = Path(temp) / "db"
        args=[files[r["binary"]],r["mode"],"write","throughput" if r["pass_name"]=="trace" else r["pass_name"],
              str(r["threads"]),str(r["size"]),str(r["ops"]),str(r["seed"]),"1","no",str(db)]
        if r["pass_name"]=="trace":
            trace = out / "write-sync.trace"
            args = ["strace","-f","-yy","-T","-e","trace=fdatasync,fsync,rename,renameat","-o",str(trace),*args]
        start=time.monotonic_ns()
        with (out/"attempts.jsonl").open("a") as h:
            print(json.dumps({"id":r["id"],"utc":time.time(),"binary":r["binary"]}),file=h,flush=True)
        proc=subprocess.run(args,capture_output=True,text=True,timeout=900)
        wall=time.monotonic_ns()-start
        data=json.loads(proc.stdout) if proc.returncode==0 else None
        with (out/"processes.jsonl").open("a") as h:
            print(json.dumps(dict(id=r["id"],exit=proc.returncode,process_wall_ns=wall,
                data=data,stderr=proc.stderr[:2000])),file=h,flush=True)
        assert proc.returncode==0, (r["id"],proc.stderr[-1500:])
        assert data["ops"]==r["ops"] and data["samples"]==(r["ops"] if r["pass_name"]=="latency" else 0)
        if r["pass_name"]=="latency": assert data["samples"]>=100000
        if r["mode"]!="memory": assert data["wal_bytes"]>0 and data["reopen_ns"]>0
        print(r["id"],"complete",flush=True)
