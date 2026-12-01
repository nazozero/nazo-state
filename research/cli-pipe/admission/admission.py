"""Run the independent V and S probes on the error-only extraction.

Usage: python3 admission.py REPO OUT
REPO must contain the pinned commits. OUT is a new path on a sync-capable Linux filesystem.
"""
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

BASE="ce9613752e4dcde5eaca050302e612e53300a7e2"
CAND="4ed294efbf535da721e2e5f7d038c04b1f92aa15"
V="43ab6b5fb549203276da8fa051780f8274ca4fb0"
S="583b0d227f1afd704e3007b7d4437b9366da99a4"
def git(root,*a):
    return subprocess.check_output(["git","-C",str(root),*a])
def prep(repo,out):
    for src in ["src/journal.rs","src/commit.rs","Cargo.toml","Cargo.lock"]:
        assert git(repo,"show",BASE+":"+src)==git(repo,"show",CAND+":"+src)
    a=git(repo,"show",BASE+":src/durable.rs");b=git(repo,"show",CAND+":src/durable.rs")
    for start,end in [(b"enum Operation",b"/// A typed store"),(b"    fn open_at(",b"    #[inline]"),(b"    pub fn set_expiration",b"    pub fn update")]:
        assert a.split(start,1)[1].split(end,1)[0]==b.split(start,1)[1].split(end,1)[0]
    assert b"RENEW" not in b and b"releasing_owner" not in b
    for arm,ref in [("old",BASE),("new",CAND)]:
        root=out/arm;root.mkdir()
        with tarfile.open(fileobj=io.BytesIO(git(repo,"archive",ref,"Cargo.toml","Cargo.lock","src","README.md","crates","tests","rust-toolchain.toml"))) as f:
            f.extractall(root,filter="data")
        ex=root/"examples";ex.mkdir()
        for name,path,commit in [("poison","research/77-independent-audit/native/poison_window.rs",V),("resource","research/77-independent-audit/durability/probe.rs",V),*[(n,"research/49-generic-recovery-boundary/"+n+".rs",S) for n in ["history","resource_order","key_identity"]]]:
            data=git(repo,"show",commit+":"+path)
            if arm=="new" and name=="poison":
                exp=b'usize::from(mode == "update" || mode == "transaction")';assert data.count(exp)==1;data=data.replace(exp,b"0")
            (ex/(name+".rs")).write_bytes(data)
        (ex/"ordinary_cost.rs").write_bytes(Path(__file__).with_name("ordinary_cost.rs").read_bytes())
def check(out,bins):
    evidence={}
    def run(arm,exe,*args,expected=0):
        r=subprocess.run([bins[arm]/exe,*map(str,args)],text=True,capture_output=True)
        assert r.returncode==expected,(arm,exe,r.stdout,r.stderr)
        return(r.stdout+r.stderr).strip()
    for arm in bins:
        evidence[arm]={}
        for mode in ["update","transaction","read","read_many"]:
            with tempfile.TemporaryDirectory(dir=out) as d:evidence[arm][mode]=run(arm,"poison",d,mode)
        for name in ["history","resource_order","key_identity"]:
            with tempfile.TemporaryDirectory(dir=out) as d:
                evidence[arm][name]=run(arm,name,*([] if name=="history" else [Path(d)/"images"]))
        for mode in ["initial","renew","checkpoint-after"]:
            with tempfile.TemporaryDirectory(dir=out) as d:
                run(arm,"resource","resource-seed",d,mode)
                wal=Path(d)/"store/state.wal";before=hashlib.sha256(wal.read_bytes()).hexdigest()
                for reader in bins:
                    msg=run(reader,"resource","resource-open",d,expected=3 if mode=="renew" else 0);run(reader,"resource","lease-check",d)
                    assert hashlib.sha256(wal.read_bytes()).hexdigest()==before
                    evidence[arm][mode+"_"+reader]=msg
    return evidence
def campaign(out,bins):
    rows=[]
    for r in range(6):
        for mode in ["get","update","tx2"]:
            for ix,arm in enumerate(["old","new"] if r%2==0 else ["new","old"]):
                v=subprocess.check_output(["taskset","-c",str(min(os.sched_getaffinity(0))),bins[arm]/"ordinary_cost",mode],text=True)
                rows.append(dict(round=r+1,order=ix+1,arm=arm,operation=mode,**json.loads(v)))
    return rows
if __name__=="__main__":
    repo=Path(sys.argv[1]);out=Path(sys.argv[2]).resolve();out.mkdir()
    prep(repo,out);bins={}
    for arm in ["old","new"]:
        target=out/("target-"+arm);bins[arm]=target/"release/examples"
        subprocess.run(["cargo","build","--release","--locked","--features","persistence","--examples"],cwd=out/arm,env={**os.environ,"CARGO_TARGET_DIR":str(target)},check=True)
    (out/"checks.json").write_text(json.dumps(check(out,bins),indent=2)+"\n")
    (out/"cost.json").write_text(json.dumps(campaign(out,bins),indent=2)+"\n")
