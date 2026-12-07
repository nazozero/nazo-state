"""Four writers with prebuilt release libraries. Arguments: main release directory, candidate release directory, result CSV."""
import csv, hashlib, itertools, json, os, subprocess, sys, tempfile
from pathlib import Path

here = Path(__file__).resolve().parent
a, b, out = map(Path,sys.argv[1:])
with tempfile.TemporaryDirectory(dir=os.environ.get("NAZO_BENCH_WORK")) as work:
    bins, identity = {}, {}
    for arm, root in (("main",a),("candidate",b)):
        bins[arm] = Path(work) / arm
        dirs = {p.parent for p in root.rglob("*.rlib")} | {p.parent for p in root.rglob("*.so")}
        deps = [arg for d in sorted(dirs) for arg in ("-L","dependency="+str(d))]
        extern = []
        for name in ("nazo_state","ahash","parking_lot"):
            [rlib] = root.rglob(f"lib{name}-*.rlib")
            extern += ["--extern",name+"="+str(rlib)]
            identity[arm+"_"+name] = hashlib.sha256(rlib.read_bytes()).hexdigest()
        cmd = ["rustc","--edition=2024","-Copt-level=3","-Ccodegen-units=1","-Clto=off",str(here/"contention.rs"),"-o",str(bins[arm]),*deps,*extern]
        subprocess.run(cmd,check=True)
        identity[arm] = hashlib.sha256(bins[arm].read_bytes()).hexdigest()
    bins["page"] = bins["candidate"]
    meta = {"sha256":identity,"affinity":sorted(os.sched_getaffinity(0)),"source":{p:hashlib.sha256((here/p).read_bytes()).hexdigest() for p in ("pages.rs","contention.rs")}}
    out.with_suffix(".json").write_text(json.dumps(meta,indent=2)+"\n")
    with out.open("w") as f:
        w=csv.writer(f,lineterminator="\n");w.writerow(["round","arm","shape","phase","iterations","wall_ns","p99_ns","samples"])
        for rnd,order in enumerate(itertools.permutations(bins),1):
            for pattern in ("cluster","spread"):
                for arm in order:
                    result=subprocess.check_output([bins[arm],arm,pattern],text=True)
                    w.writerow([rnd,arm,pattern,*next(csv.reader(result.splitlines()))])
                    f.flush()
