"""Run the existing typed transaction and shared-counter consumers across two source trees."""
import csv
import itertools
import os
from pathlib import Path
import subprocess
import sys
import zipfile

base, current, output = map(Path, sys.argv[1:])
archive = current / "research/full-path-after-142/receipts.zip"
with zipfile.ZipFile(archive) as z:
    counter = z.read("overlap/consumers/counters.rs")
embedded = (current / "research/encoded-engine/embedded.rs").read_text()
# Extract the original measured pair transaction and measurement routine, avoiding obsolete codecs.
pair = (embedded[:embedded.index("struct Account")] +
        embedded[embedded.index("fn cpu_ns("):embedded.index('    if mode == "record"')] + '}\n')
cpus = sorted(os.sched_getaffinity(0))
workers = min(4, len(cpus))
bins = []
for tree in (base, current):
    for name, data in (("counter146", counter), ("pair146", pair.encode())):
        src = tree / "examples" / (name + ".rs")
        with src.open("xb") as f:
            f.write(data)
        try:
            subprocess.run(["cargo", "build", "--locked", "--release", "--features", "persistence",
                            "--example", name], cwd=tree, check=True)
        finally:
            src.unlink()
    bins.append(tree / "target/release/examples")
with output.open("w", newline="") as out:
    rows = csv.writer(out)
    rows.writerow(("round","arm","case","operations","elapsed_ns","cpu_ns","p99_ns","handovers"))
    for i, order in enumerate(itertools.permutations("AXB")):
        for case in ("tx2","decimal","field"):
            for arm in order:
                exe = bins[arm == "B"]
                if case == "tx2":
                    args = ["taskset","-c",str(cpus[0]),exe / "pair146", case, "524288"]
                    phase,n,wall,pss,p95,p99,p999,cpu,_ = subprocess.check_output(args,text=True).strip().split(",")
                    rows.writerow((i,arm,case,n,wall,cpu,p99,""))
                else:
                    if cpus[:workers] != list(range(workers)):
                        raise RuntimeError("the inherited counter driver pins workers starting at CPU 0")
                    args = [exe / "counter146", case, "100000", str(workers)]
                    t,n,wall,cpu,p99,p999,h = subprocess.check_output(args,text=True).strip().split(",")
                    rows.writerow((i,arm,case,int(n)*int(t),wall,cpu,p99,h))
                out.flush()
