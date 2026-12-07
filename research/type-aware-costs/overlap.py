"""Compare writer delay across baseline, separate writes and vectored writes."""
import csv
import hashlib
import itertools
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

repo = Path(sys.argv[1]).resolve()
out = Path(sys.argv[2]).resolve()
out.mkdir(parents=True, exist_ok=True)
revisions = {"A":"708e314b879676d449bd75812e6137da0dd9258a",
             "D":"9e33108d966e8d6bcadcfe2d5a1e0f1c549efd0e","E":"HEAD"}
with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    bins = {}
    with (out/"builds.txt").open("w") as ids:
        for arm, rev in revisions.items():
            tree = root/arm
            tree.mkdir()
            commit = subprocess.check_output(["git","-C",repo,"rev-parse",rev],text=True).strip()
            archive = subprocess.Popen(["git","-C",repo,"archive",commit,"Cargo.toml","Cargo.lock","src","crates","README.md"],stdout=subprocess.PIPE)
            subprocess.run(["tar","xf","-","-C",tree],stdin=archive.stdout,check=True)
            assert archive.wait() == 0
            (tree/"examples").mkdir()
            shutil.copyfile(repo/"research/type-aware-costs/overlap.rs",tree/"examples/overlap.rs")
            subprocess.run(["cargo","build","--release","--locked","--features","persistence","--example","overlap"],cwd=tree,check=True)
            bins[arm] = tree/"target/release/examples/overlap"
            print(arm, commit, hashlib.sha256(bins[arm].read_bytes()).hexdigest(), file=ids)
    with (out/"windows.csv").open("w",buffering=1) as f:
        writer = csv.writer(f)
        writer.writerow("rows width shape round position arm cp_start cp_end cp_cpu writer_start writer_end rss_before hwm".split())
        for n,width,shape in [(131072,16,"dense"),(4096,16384,"permanent"),(1024,65536,"permanent"),
                              (128,524288,"permanent"),(16,4194304,"permanent")]:
            env = dict(os.environ, CP_WIDTH=str(width), CP_ROWS=str(n))
            with tempfile.TemporaryDirectory(dir=out) as fixture:
                subprocess.run([bins["A"],"seed",shape,fixture],env=env,check=True)
                for r,order in enumerate(itertools.permutations(bins)):
                    for pos,arm in enumerate(order):
                        with tempfile.TemporaryDirectory(dir=out) as window:
                            shutil.copytree(fixture,window,dirs_exist_ok=True)
                            line = subprocess.check_output([bins[arm],"measure",shape,window],env=env,text=True)
                            subprocess.run([bins["E" if arm=="A" else "A"],"verify",shape,window],env=env,check=True)
                        writer.writerow([n,width,shape,r,pos,arm,*map(int,line.strip().split(","))])
