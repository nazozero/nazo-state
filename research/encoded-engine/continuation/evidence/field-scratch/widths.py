"""Compile the additional driver against each arm's built fixed-clock library."""
import csv
import itertools
import os
import sys
from pathlib import Path
import subprocess

repo, paths, cpu = Path(sys.argv[1]), Path(sys.argv[2]), int(sys.argv[3])
sys.path.insert(0, str(repo / "research/encoded-engine/persistence"))
from compile_bench import build
os.sched_setaffinity(0, {cpu})
for arm in ("before", "after"):
    build(paths / "widths.rs", paths / ("widths-" + arm), paths / ("build-" + arm) / "release", False)
with (paths / "results/widths.csv").open("w") as f:
    w = csv.writer(f, lineterminator="\n")
    w.writerow("round,arm,width,mode,count,wall_ns,cpu_ns,p99_ns".split(","))
    for i,order in enumerate(itertools.permutations(("before","same","after")), 1):
        for width in ("8","32","33","512"):
            for mode in ("accept","reject"):
                for arm in order:
                    binary = paths / ("widths-" + ("before" if arm=="same" else arm))
                    row = subprocess.check_output([binary,width,mode],text=True).strip().split(",")
                    w.writerow([i,arm,width,mode,*row])
                f.flush()
