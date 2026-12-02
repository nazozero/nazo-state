"""Independent P50 diagnostic. The two worktrees remain clean. Needs Rust/Cargo 1.100.0 and Linux."""
from pathlib import Path
import csv
import gzip
import hashlib
import itertools
import json
import os
import statistics
import struct
import subprocess
import sys
import tempfile
import time

candidate, baseline, work, out = (Path(p).resolve() for p in sys.argv[1:])
work.mkdir(parents=True, exist_ok=True)
out.mkdir(parents=True, exist_ok=False)
def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
def get(*args):
    return subprocess.check_output(args,text=True).strip()
assert "0ef1bc386059596dada8fb65b50425aab2ea637a" in get("rustc","-vV")
assert get("git","-C",candidate,"rev-parse","HEAD")=="ce422b49ea39d3f22c20fde72a5d0488d942d4a6"
assert get("git","-C",baseline,"rev-parse","HEAD")=="5498d2ee9c779de99644a19342225681ce82d7e4"
original=candidate/"examples/reliability_probe.rs"
text=original.read_text()
anchor="        all_lat.sort_unstable();"
assert text.count(anchor)==1
# Only the measurement driver is generated. Receipt export is after CPU, wall, RSS,
# PSS and reopen measurement; no calls or extra timing instructions in the API loop.
extra='''
        if !all_lat.is_empty() {
            use std::io::{BufWriter, Write};
            let mut hist=BufWriter::new(fs::File::create(std::env::var("U21502_RAW").unwrap()).unwrap());
            for delay in &all_lat { hist.write_all(&delay.to_le_bytes()).unwrap(); }
            hist.flush().unwrap();
        }'''
driver=work/"u21502_distribution.rs"
driver.write_text(text.replace(anchor,anchor+extra))
ident={"source_probe_sha256":sha(original),"reported_driver_sha256":sha(driver),"rustc":get("rustc","-vV"),
       "mount":get("findmnt","-no","SOURCE,FSTYPE,OPTIONS","-T",out),"cpus":sorted(os.sched_getaffinity(0)),"arms":{}}
binaries={}
for label,tree in (("A",baseline),("B",candidate)):
    target=work/("target-"+label)
    result=subprocess.run(["cargo","build","--release","--locked","-p","nazo-state","--features","persistence",
                           "--message-format=json","--target-dir",str(target)],cwd=tree,check=True,capture_output=True,text=True)
    compiler=[json.loads(line) for line in result.stdout.splitlines()]
    lib=next(Path(f) for j in compiler if j.get("target",{}).get("name")=="nazo_state" for f in j.get("filenames",[]) if f.endswith(".rlib"))
    dirs=sorted({f.parent for f in target.rglob("*.rlib")}|{f.parent for f in target.rglob("lib*.so")})
    binary=work/("u21502-distribution-"+label)
    cmd=["rustc","--edition","2024","-C","opt-level=3","-C","codegen-units=1","-C","debuginfo=1",
         "--cfg",'feature="persistence"']
    if label=="B":cmd+=["--cfg","write_candidate"]
    cmd += [str(driver),"--extern","nazo_state="+str(lib),*[v for d in dirs for v in ("-L","dependency="+str(d))],"-o",str(binary)]
    subprocess.run(cmd,check=True)
    ident["arms"][label]={"commit":get("git","-C",tree,"rev-parse","HEAD"),"elf_sha256":sha(binary),"rlib_sha256":sha(lib),
                         "lock_sha256":sha(tree/"Cargo.lock"),"rustc_args":cmd}
    binaries[label]=binary
(out/"identity.json").write_text(json.dumps(ident,indent=2)+"\n")
# One bounded distribution witness per arm of each named cell. No cross-host
# or between-arm ranking is inferred from a single observation.
plan=[]
for mode,threads,size,n,arms in [("memory",4,4096,262144,"AB"),("memory",4,4096,1048576,"BA"),
                                   ("sync",1,64,102400,"AB"),("sync",4,64,102400,"BA"),
                                   ("write",4,4096,102400,"B")]:
    for arm in arms:plan.append(dict(mode=mode,threads=threads,size=size,n=n,arm=arm))
(out/"plan.json").write_text(json.dumps(plan,indent=2)+"\n")
for r in plan:
    arm,mode,n=r["arm"],r["mode"],r["n"]
    label=f'{mode}-{r["threads"]}-{n}-{arm}'
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        raw=Path(tmp)/"latencies.bin"
        args=[str(binaries[arm]),mode,"write","latency",str(r["threads"]),str(r["size"]),str(n),"21502991","1","no",str(Path(tmp)/"db")]
        t=time.monotonic_ns()
        pr=subprocess.run(args,env=dict(os.environ,U21502_RAW=str(raw)),capture_output=True,text=True,timeout=900)
        assert pr.returncode==0,(label,pr.stderr)
        d=json.loads(pr.stdout)
        data=raw.read_bytes()
        assert len(data)==8*n and d["samples"]==n and d["ops"]==n
        values=[v for (v,) in struct.iter_unpack("<Q",data)]
        assert all(a<=b for a,b in zip(values,values[1:]))
        q={f"p{name}_ns":values[(n*num+999)//1000-1] for name,num in (("50",500),("95",950),("99",990),("999",999))}
        assert all(q[k]==d[k] for k in ("p95_ns","p99_ns","p999_ns"))
        # Lossless histogram is sufficient to reproduce all nearest ranks.
        hname="hist-"+label+".csv.gz"
        with gzip.open(out/hname,"wt") as f:
            writer=csv.writer(f);writer.writerow(("latency_ns","count"))
            for value, group in itertools.groupby(values):writer.writerow((value,sum(1 for _ in group)))
        rec=dict(**r,seed=21502991,elf=ident["arms"][arm]["elf_sha256"],data=d,quantiles=q,
                 histogram=hname,histogram_sha256=sha(out/hname),sorted_vector_sha256=hashlib.sha256(data).hexdigest())
        with (out/"witnesses.jsonl").open("a") as f:print(json.dumps(rec),file=f,flush=True)
        print(label, q, flush=True)
