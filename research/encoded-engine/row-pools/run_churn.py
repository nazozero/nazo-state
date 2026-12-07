"""Single-shard ownership and allocation controls sharing the physical panel builder."""
import argparse
import csv
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import tempfile

from run import ARMS, BASE, TREE, HERE, ORDERS, build

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("output", type=Path)
p.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
args = p.parse_args()
with tempfile.TemporaryDirectory(dir=os.environ.get("NAZO_BENCH_WORK")) as tmp:
    bins = {arm: build(Path(tmp), arm, True, "churn.rs") for arm in ARMS}
    receipt = {"base": BASE, "source_tree": TREE, "cpu": args.cpu, "updates_per_loop": 524288,
               "rustc": subprocess.check_output(["rustc", "-Vv"], text=True),
               "source_sha256": {n: sha256((HERE/n).read_bytes()).hexdigest()
                                  for n in ["churn.rs", "compact.rs", "lazy-deadline.patch.gz"]},
               "binary_sha256": {a: sha256(b.read_bytes()).hexdigest() for a, b in bins.items()}}
    with args.output.open("w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(["round","arm","phase","wall_ns","malloc","realloc","free","preserved_ptr"])
        for rnd, order in enumerate(ORDERS):
            for case in ("single", "anchored", "take"):
                for idx in order:
                    arm=ARMS[idx]
                    result=subprocess.check_output(["taskset","-c",str(args.cpu),str(bins[arm]),case],text=True)
                    w.writerow([rnd,arm,*next(csv.reader([result.strip()]))])
    args.output.with_suffix(".json").write_text(json.dumps(receipt,indent=2)+"\n")
