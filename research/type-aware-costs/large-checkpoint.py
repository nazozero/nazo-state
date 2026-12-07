"""Pair fresh, reopened public-API checkpoints on one filesystem."""
import csv
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

base, candidate, output = map(Path, sys.argv[1:])
output.mkdir(parents=True, exist_ok=True)
probe = candidate / "research/encoded-path-costs/checkpoint/probe.rs"
with tempfile.TemporaryDirectory() as temp:
    bins = {}
    for arm, tree in (("A", base), ("B", candidate)):
        build = Path(temp) / arm
        build.mkdir()
        archive = subprocess.Popen(["git", "-C", tree, "archive", "HEAD", "Cargo.toml", "Cargo.lock", "src", "crates", "README.md"], stdout=subprocess.PIPE)
        subprocess.run(["tar", "xf", "-", "-C", build], stdin=archive.stdout, check=True)
        assert archive.wait() == 0
        (build / "examples").mkdir()
        shutil.copyfile(probe, build / "examples/checkpoint.rs")
        subprocess.run(["cargo", "build", "--locked", "--release", "--features", "persistence", "--example", "checkpoint"], cwd=build, check=True)
        bins[arm] = build / "target/release/examples/checkpoint"
    with (output/"windows.csv").open("w", buffering=1) as f:
        w = csv.writer(f)
        w.writerow(["rows","width","round","position","arm","wall_ns","cpu_ns","rss_before_kib","pss_before_kib","hwm_kib","pss_after_kib","file_bytes"])
        for rows, width in [(0,0),(131072,16),(4096,16384),(128,524288),(16,4194304)]:
            with tempfile.TemporaryDirectory(dir=output) as fixture:
                common = [str(rows),str(width)]
                subprocess.run([bins["A"],"seed",fixture,*common],check=True)
                for r in range(8):
                    order = "AB" if r % 2 == 0 else "BA"
                    for pos, arm in enumerate(order):
                        with tempfile.TemporaryDirectory(dir=output) as work:
                            shutil.copytree(fixture, work, dirs_exist_ok=True)
                            data = subprocess.check_output([bins[arm],"measure",work,*common],text=True)
                        w.writerow([rows,width,r,pos,arm,*map(int,data.strip().split(","))])
