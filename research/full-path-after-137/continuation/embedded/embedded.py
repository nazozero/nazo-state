"""Isolated typed read allocation and frozen numeric consumer experiment; Linux x86-64."""
import csv
import hashlib
import itertools
import json
import math
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile

ROOT = Path(subprocess.check_output(["git", "rev-parse", "--show-toplevel"], text=True).strip())
HERE = Path(__file__).resolve().parent
OUT = Path(sys.argv[1]).resolve()
OUT.mkdir(parents=True, exist_ok=True)
FROZEN = "dbfa80008352e31cea75b6faea7345abd93a4205"
CPUS = sorted(os.sched_getaffinity(0))
assert len(CPUS) >= 2
CPU = str(CPUS[0])
TWO = f"{CPUS[0]},{CPUS[-1]}"
ORDER = list(itertools.permutations(("A", "AA", "B")))
def call(args, **kw):
    return subprocess.check_output(args, text=True, **kw).strip()
def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()
def patch(s, a, b):
    assert s.count(a) == 1, a
    return s.replace(a, b)
def identity(p):
    with tempfile.NamedTemporaryFile() as tmp:
        subprocess.run(["objcopy", "--dump-section", ".text="+tmp.name, p], check=True)
        tmp.seek(0)
        h = hashlib.sha256(tmp.read()).hexdigest()
    return {"elf": sha(p), "text": h}
def raw_window(binary, mode, shards, width, n):
    line = call(["taskset","-c",CPU,binary,mode,str(shards),str(width),str(n)], timeout=90).split(",")
    assert line[:4] == [mode,str(shards),str(width),str(n)]
    return [mode,*map(int,line[1:])]
def open_rows(name, fields):
    f=(OUT/name).open("w",newline="")
    w=csv.DictWriter(f, fieldnames=fields)
    w.writeheader()
    return f,w
def ratios(values):
    return [b/math.sqrt(a*aa) for a,aa,b in zip(values["A"],values["AA"],values["B"])]
def median(x): return round(statistics.median(x),6)

def read_arm(root):
    base = root/"A"
    base.mkdir()
    with tempfile.TemporaryFile() as t:
        subprocess.run(["git","archive",FROZEN,"Cargo.toml","Cargo.lock","src","crates","README.md","rust-toolchain.toml"], cwd=ROOT,stdout=t,check=True)
        t.seek(0); subprocess.run(["tar","xf","-","-C",base],stdin=t,check=True)
    shutil.copytree(base,root/"B")
    before=(base/"src/codec.rs").read_text()
    after=patch(before,"let refs: Vec<_> = encoded.iter().map(AsRef::as_ref).collect();",
        "let refs: smallvec::SmallVec<[_; crate::MAX_READ_KEYS]> =\n            encoded.iter().map(AsRef::as_ref).collect();")
    (root/"B/src/codec.rs").write_text(after)
    import difflib
    (OUT/"counterfactual.patch").write_text("".join(difflib.unified_diff(before.splitlines(True),after.splitlines(True),"a/src/codec.rs","b/src/codec.rs")))
    ids={"candidate":FROZEN,"src_tree":call(["git","rev-parse",FROZEN+":src"]),
         "crates_tree":call(["git","rev-parse",FROZEN+":crates"]),"probe":sha(HERE/"probe.rs"),
         "script":sha(Path(__file__)),"rustc":call(["rustc","-vV"]),"platform":platform.platform(),
         "cpu_set":CPUS,"batch_cpu":CPU,"numeric_cpus":TWO}
    binaries={}
    for arm in ("A","B"):
        tree=root/arm
        ex=tree/"examples"; ex.mkdir(exist_ok=True)
        for name in ("measure","counts"):
            shutil.copyfile(HERE/"probe.rs",ex/(name+".rs"))
            cmd=["cargo","rustc","--locked","--release","--example",name]
            if name=="counts": cmd+=["--","--cfg","count_alloc"]
            subprocess.run(cmd,cwd=tree,check=True)
            binaries[arm,name]=tree/"target/release/examples"/name
            ids[arm+"_"+name]=identity(binaries[arm,name])
        ids[arm+"_codec"]=sha(tree/"src/codec.rs")
        (OUT/(arm+"-stack.csv")).write_text("shards,width,live_callback_depth_bytes\n"+call([binaries[arm,"measure"],"depth"])+"\n")
        (OUT/(arm+"-contracts.txt")).write_text(call([binaries[arm,"measure"],"contracts"],timeout=15)+"\n")
    for name in ("measure","counts"):
        assert ids["A_"+name]["text"] != ids["B_"+name]["text"]
    (OUT/"identity.json").write_text(json.dumps(ids,indent=2)+"\n")
    fields="mode shards width n wall_ns cpu_ns alloc_or_realloc requested_bytes p99_ns p999_ns samples".split()
    widths=[0,1,2,4,8,16,32,64]
    f,w=open_rows("allocations.csv",["arm"]+fields)
    with f:
        for arm,mode,shards,width in itertools.product(["A","B"],["typed","raw"],[1,64],widths):
            row=raw_window(binaries[arm,"counts"],mode,shards,width,512)
            w.writerow({"arm":arm,**dict(zip(fields,row))})
    f,w=open_rows("windows.csv",["round","order","arm"]+fields)
    with f:
        for r in range(6):
            for nr,(mode,shards,width) in enumerate(itertools.product(["typed","raw"],[1,64],widths)):
                order=ORDER[(r+nr)%6]
                for i,arm in enumerate(order):
                    n=max(40000,262144//(width or 1))
                    rows=raw_window(binaries["A" if arm=="AA" else arm,"measure"],mode,shards,width,n)
                    w.writerow({"round":r,"order":i,"arm":arm,**dict(zip(fields,rows))})
                f.flush()
    rows=list(csv.DictReader((OUT/"windows.csv").open()))
    f,w=open_rows("pairs.csv","mode shards width A_cpu_ns_op B_cpu_ns_op B_cpu_ratio B_wall_ratio B_p99_ratio B_p999_ratio lower_cpu_of_6 AA_A_cpu_ratio".split())
    with f:
        for mode,shards,width in itertools.product(["typed","raw"],[1,64],widths):
            sub=[v for v in rows if (v["mode"],v["shards"],v["width"])==(mode,str(shards),str(width))]
            def group(col):
                return {a:[int(v[col])/(int(v["n"]) if col in ("cpu_ns","wall_ns") else 1) for v in sub if v["arm"]==a] for a in ("A","AA","B")}
            g=group("cpu_ns"); rc=ratios(g); raa=[b/a for a,b in zip(g["A"],g["AA"])]
            w.writerow(dict(zip(w.fieldnames,[mode,shards,width,median(g["A"]),median(g["B"]),median(rc),median(ratios(group("wall_ns"))),median(ratios(group("p99_ns"))),median(ratios(group("p999_ns"))),sum(v<1 for v in rc),median(raa)])))
    return ids

TYPED_IMPL="""
struct Typed(nazo_state::TypedStore<[u8], nazo_state::DecimalI64>);
impl Engine for Typed {
    fn borrow(&self, k: &[u8]) -> u8 { self.0.raw().borrow(k) }
    fn owned(&self, k: &[u8]) -> Vec<u8> { self.0.raw().owned(k) }
    fn put(&self, k: &[u8], v: &[u8]) { self.0.raw().set(k,v) }
    fn take(&self, k: &[u8]) -> Vec<u8> { self.0.raw().take(k).unwrap() }
    fn incr(&self, k: &[u8]) -> i64 {
        self.0.update(k, |e| {
            let e=e.unwrap();
            let n=e.value.checked_add(1).unwrap();
            Ok((Change::Put {value:nazo_state::DecimalI64(n),expires_at:e.expires_at},n))
        }).unwrap()
    }
    fn fence(&self) {}
}
"""
def numeric(root,ids):
    driver="research/encoded-engine/continuation/evidence/adoption/embedded/driver"
    tree=root/"numeric"
    tree.mkdir()
    src=tree/"src";src.mkdir()
    for p in ("Cargo.lock","Cargo.toml","src/main.rs"):
        (tree/p).write_bytes(subprocess.check_output(["git","show",FROZEN+":"+driver+"/"+p],cwd=ROOT))
    p=tree/"Cargo.toml"
    p.write_text(patch(p.read_text(),'path="/home/agent/ns133-report"',"path="+json.dumps(str(root/"A"))))
    p=src/"main.rs";ids["historical_driver"]=sha(p)
    s=patch(p.read_text(),"impl Engine for ByteStore {",TYPED_IMPL+"\nimpl Engine for ByteStore {")
    s=patch(s,'("nazo", "memory") => run(&c, || ByteStore::new(64)),','("nazo", "memory") => run(&c, || ByteStore::new(64)),\n        ("typed", "memory") => run(&c, || Typed(nazo_state::TypedStore::from_bytes(std::sync::Arc::new(ByteStore::new(64))))),')
    p.write_text(s)
    ids["numeric_driver"]=sha(p);ids["numeric_lock"]=sha(tree/"Cargo.lock")
    subprocess.run(["cargo","build","--locked","--release"],cwd=tree,check=True)
    exe=tree/"target/release/embedded-adoption";ids["numeric_executable"]=identity(exe)
    (OUT/"identity.json").write_text(json.dumps(ids,indent=2)+"\n")
    rows=[]
    with (OUT/"numeric.jsonl").open("w") as f:
        for ncall in (1,2):
            for r,order in enumerate(itertools.permutations(["nazo","typed","kevy"])):
                for slot,arm in enumerate(order):
                    v=json.loads(call(["taskset","-c",CPU if ncall==1 else TWO,exe,arm,"memory","atomic-incr","64",str(ncall),"1048576","32",str(0x33C0FFEE+r*313),root/"unused"],timeout=120))
                    assert v["verified_rows"]==32 and v["ops"]==1048576 and v["samples"]==32768
                    v.update(round=r,order=slot)
                    rows.append(v);print(json.dumps(v),file=f,flush=True)
    f,w=open_rows("numeric-summary.csv","callers arm qps cpu_ns_op p99_us p999_us qps_vs_legacy cpu_vs_legacy p99_vs_legacy".split())
    with f:
        for ncall,arm in itertools.product([1,2],["nazo","typed","kevy"]):
            sub=sorted((v for v in rows if v["callers"]==ncall and v["engine"]==arm),key=lambda v:v["round"])
            ref=sorted((v for v in rows if v["callers"]==ncall and v["engine"]=="nazo"),key=lambda v:v["round"])
            w.writerow(dict(zip(w.fieldnames,[ncall,arm,*[median([v[k] for v in sub]) for k in ["qps","cpu_ns_op","p99_us","p999_us"]],*[median([v[k]/u[k] for v,u in zip(sub,ref)]) for k in ["qps","cpu_ns_op","p99_us"]]])))
with tempfile.TemporaryDirectory() as tmp:
    root=Path(tmp)
    ids=read_arm(root)
    numeric(root,ids)
for name in ("pairs.csv","numeric-summary.csv"):
    print(name, (OUT/name).read_text(),sep="\n")
