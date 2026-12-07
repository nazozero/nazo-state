"""Compare decoded-key locality with both frozen raw engines. Arguments are main, candidate and output CSV."""
import csv, hashlib, itertools, json, os, subprocess, sys, tempfile
from pathlib import Path

source = Path(__file__).resolve().parent
main, candidate, output = map(Path,sys.argv[1:4])
contention = sys.argv[4:] == ["--contention"]
with tempfile.TemporaryDirectory(dir=os.environ.get("NAZO_BENCH_WORK")) as tmp:
    bins = {}
    for name, root in (("main",main),("candidate",candidate)):
        p = Path(tmp) / name
        (p/"src").mkdir(parents=True)
        for inp,out in ((("contention.rs" if contention else "compare.rs"),"main.rs"),("pages.rs","pages.rs")):
            (p/"src"/out).write_bytes((source/inp).read_bytes())
        (p/"Cargo.toml").write_text(f"""[package]
name="page-test"
version="0.0.0"
edition="2024"
[workspace]
[dependencies]
nazo-state={{path="{root.resolve()}"}}
ahash={{version="0.8.12",default-features=false,features=["std","runtime-rng"]}}
parking_lot="0.13.0"
[profile.release]
lto="thin"
codegen-units=1
""")
        (p/"Cargo.lock").write_bytes((root/"Cargo.lock").read_bytes())
        subprocess.run(["cargo","build","--offline","--release"],cwd=p,check=True)
        bins[name]=p/"target/release/page-test"
    bins["page"]=bins["candidate"]
    if not contention:
        subprocess.run([bins["page"],"control"],check=True)
    identity={arm:hashlib.sha256(bin.read_bytes()).hexdigest() for arm,bin in bins.items()}
    meta={"binaries":identity,"trees":{k:subprocess.check_output(["git","rev-parse","HEAD^{tree}"],cwd=r,text=True).strip() for k,r in (("main",main),("candidate",candidate))},"cpus":sorted(os.sched_getaffinity(0)),"mode":"four writers" if contention else "point operations and ownership control"}
    output.with_suffix(".json").write_text(json.dumps(meta,indent=2)+"\n")
    with output.open("w") as f:
        w=csv.writer(f,lineterminator="\n")
        columns=["thread_cpu_ns","net_pss_kib"] if not contention else []
        w.writerow(["round","arm","shape","phase","iterations","wall_ns",*columns,"p99_ns","samples"])
        for rnd,order in enumerate(itertools.permutations(bins),1):
            for pattern in (("cluster","spread") if contention else ("dense","sparse","boundary","mixed","widen","other-key","ttl")):
                for arm in order:
                    result=subprocess.check_output([bins[arm],arm,pattern,"131072"],text=True)
                    for row in csv.reader(result.splitlines()):
                        w.writerow([rnd,arm,pattern,*row])
                    f.flush()
