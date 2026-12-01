"""Rebuild pinned code and unchanged independent probes, then run paired Linux measurements.
Run in a Git checkout containing all four pinned commits. --prepare alone may run on Windows.
"""
import argparse
import csv
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile

BASE = "ce9613752e4dcde5eaca050302e612e53300a7e2"
CAND = "e5bfb1c5bb7b57797bd87d3b25bed78ac605990d"
AUTO = "b8cd00fa89943f47eb30ce3f774488265f0da232"
V = "43ab6b5fb549203276da8fa051780f8274ca4fb0"
S = "583b0d227f1afd704e3007b7d4437b9366da99a4"
HERE = Path(__file__).resolve().parent


def git(*args):
    return subprocess.check_output(["git", "-C", str(HERE.parents[2]), *args])

def prepare(out, generation):
    out.mkdir(parents=True, exist_ok=False)
    sha_new = CAND if generation=="explicit" else AUTO
    (out/"generation").write_text(generation)
    for arm,sha in [("old",BASE),("new",sha_new)]:
        data = git("archive",sha,"src","Cargo.toml","Cargo.lock","rust-toolchain.toml","README.md","crates")
        dest = out / arm
        dest.mkdir()
        with tarfile.open(fileobj=io.BytesIO(data)) as tar: tar.extractall(dest,filter="data")
        probes=dest/"examples"
        probes.mkdir()
        for name,rev,source in [
            ("resource",V,"research/77-independent-audit/durability/probe.rs"),
            ("poison",V,"research/77-independent-audit/native/poison_window.rs"),
            *[(name,S,f"research/49-generic-recovery-boundary/{name}.rs") for name in ["history","key_identity","resource_order"]]
        ]:
            src=git("show",f"{rev}:{source}")
            if name=="poison" and arm=="new":
                old=b'usize::from(mode == "update" || mode == "transaction")'
                assert src.count(old)==1
                src=src.replace(old,b'0')
            if name=="resource":
                (probes/"ordinary.rs").write_bytes(src)
                if arm=="new" and generation=="explicit":
                    assert src.count(b".set_expiration(")==1
                    src=src.replace(b".set_expiration(",b".set_expiration_releasing_owner(")
            (probes/f"{name}.rs").write_bytes(src)
        cost=(HERE/"cost.rs").read_bytes()
        if arm=="new" and generation=="explicit":
            assert cost.count(b".set_expiration(")==1
            cost=cost.replace(b".set_expiration(",b".set_expiration_releasing_owner(")
        (probes/"cost.rs").write_bytes(cost)
        (probes/"predecessor.rs").write_bytes((HERE/"predecessor.rs").read_bytes())
    (out/"run.py").write_bytes(Path(__file__).read_bytes())

def execute(out):
    assert "release: 1.100.0" in subprocess.check_output(["rustc","-Vv"],text=True)
    result=out/"results";result.mkdir()
    arm_bin={}
    for arm in ["old","new"]:
        source=out/arm
        target=out/f"build-{arm}"
        subprocess.run(["cargo","build","--locked","--release","--features","persistence","--examples"],
                       env={**os.environ,"CARGO_TARGET_DIR":str(target)},cwd=source,check=True)
        arm_bin[arm]=target/"release/examples"
    def call(arm, exe, *args, expected=0):
        p=subprocess.run([str(arm_bin[arm]/exe),*map(str,args)],text=True,capture_output=True)
        if p.returncode!=expected: raise RuntimeError((arm,exe,args,p.returncode,p.stdout,p.stderr))
        return (p.stdout+p.stderr).strip()
    def digest(path): return hashlib.sha256(path.read_bytes()).hexdigest()
    checks=[]
    generation=(out/"generation").read_text()
    for arm in arm_bin:
        for case in ["initial","renew","checkpoint-before","checkpoint-after"]:
            with tempfile.TemporaryDirectory(dir=out) as td:
                call(arm,"resource","resource-seed",td,case)
                path=Path(td)/"store/state.wal"; before=digest(path)
                for reader in arm_bin:
                    call(reader,"resource","lease-check",td)
                    fails=case in ["renew","checkpoint-before"] and (arm=="old" or reader=="old")
                    msg=call(reader,"resource","resource-open",td,expected=3 if fails else 0)
                    assert ("OPEN InvalidData" if fails else "OPEN ok live") in msg and before==digest(path)
                    call(reader,"resource","lease-check",td)
                    checks.append(dict(case=case,writer=arm,reader=reader,outcome=msg,wal_sha256=before,wal_bytes=path.stat().st_size))
        with tempfile.TemporaryDirectory(dir=out) as td:
            receipt=call(arm,"predecessor",td)
            want=arm=="old" or generation=="explicit"
            assert ("ok="+str(want).lower()) in receipt and "live_after_close=0" in receipt
            checks.append(dict(arm=arm,case="needs_living_predecessor",output=receipt))
        if generation=="explicit" and arm=="new":
            with tempfile.TemporaryDirectory(dir=out) as td:
                call(arm,"ordinary","resource-seed",td,"renew")
                msg=call(arm,"ordinary","resource-open",td,expected=3)
                assert "WouldBlock" in msg
                checks.append(dict(arm=arm,case="exclusive_on_ordinary_API",output=msg))
        for name in ["read","read_many","update","transaction"]:
            with tempfile.TemporaryDirectory(dir=out) as td:
                checks.append(dict(arm=arm,case=name,output=call(arm,"poison",td,name)))
        for name in ["history","key_identity","resource_order"]:
            with tempfile.TemporaryDirectory(dir=out) as td:
                args=[] if name=="history" else [Path(td)/"images"]
                checks.append(dict(arm=arm,case=name,output=call(arm,name,*args)))
    (result/"correctness.json").write_text(json.dumps(checks,indent=2)+"\n")
    identity={"cpu":next(l.split(":",1)[1].strip() for l in Path("/proc/cpuinfo").read_text().splitlines() if l.startswith("model name")),
              "cpu_allowed":sorted(os.sched_getaffinity(0)), "cpu_max":Path("/sys/fs/cgroup/cpu.max").read_text().strip(),
              "kernel":os.uname().release,"compiler":subprocess.check_output(["rustc","-Vv"],text=True),
              "mount":subprocess.check_output(["stat","-f","-c","%T",str(out)],text=True).strip(),
              "elf_sha256":{a:{n:digest(b/n) for n in ["resource","poison","history","key_identity","resource_order","predecessor","ordinary","cost"]} for a,b in arm_bin.items()}}
    (result/"identity.json").write_text(json.dumps(identity,indent=2)+"\n")
    with (result/"rounds.csv").open("w",newline="") as f, (result/"lifecycle.csv").open("w",newline="") as g:
        w=csv.writer(f);life=csv.writer(g)
        w.writerow("round,order,arm,size,role,op,n,timed,wall_ns,cpu_ns,rss_kib,pss_kib,p95_ns,p99_ns,p999_ns".split(","))
        life.writerow("round,order,arm,size,role,wal_bytes,open_ns,open_cpu_ns,rss_kib,pss_kib,checkpoint_ns,checkpoint_open_ns".split(","))
        for r in range(6):
            for j,(work,size) in enumerate([("memory",8),("sync",64),("sync",4096)]):
                for t,role in enumerate(["capacity","tail"]):
                    arms=["new","old"] if (r+j+t)%2 else ["old","new"]
                    for order,arm in enumerate(arms):
                        with tempfile.TemporaryDirectory(dir=out) as td:
                            lines=call(arm,"cost",work,td,size,role).splitlines()
                            for row in csv.reader(lines):
                                (life if row[0]=="lifecycle" else w).writerow([r+1,order+1,arm,size,role]+(row[1:] if row[0]=="lifecycle" else row))
                        f.flush();g.flush()

if __name__=="__main__":
    p=argparse.ArgumentParser();p.add_argument("action",choices=["prepare","run"]);p.add_argument("output",type=Path);p.add_argument("--generation",choices=["explicit","automatic"],default="explicit");a=p.parse_args()
    if a.action=="prepare": prepare(a.output.resolve(),a.generation)
    else: execute(a.output.resolve())
