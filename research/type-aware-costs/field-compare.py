"""Measure full after-image field writes with a clock-only ablation and baseline."""
import csv
import hashlib
import itertools
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

base, candidate, out = [Path(a).resolve() for a in sys.argv[1:]]
probe = "research/state-change-costs/field/probe.rs"
out.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory() as tmp:
    bins = {}
    for arm, tree in (("A", base), ("B", candidate), ("B-eager", candidate)):
        t = Path(tmp) / arm
        t.mkdir()
        for name in ["Cargo.toml","Cargo.lock","README.md"]:
            shutil.copy2(tree/name, t/name)
        for name in ["src","crates"]:
            shutil.copytree(tree/name,t/name)
        (t/"examples").mkdir()
        shutil.copyfile(tree/probe, t/"examples/field.rs")
        if arm == "B-eager":
            # Restore just the two original call sites and the original Operation builder.
            p = t/"src/durable.rs"
            source, old = p.read_text(), (base/"src/durable.rs").read_text()
            for start, end in (("    fn append_change<","    pub(crate) fn edit_field<"),
                               ("    fn append_changes<","    pub fn replace_many_owned")):
                left, right = source.index(start), source.index(end,source.index(start))
                source = source[:left]+old[old.index(start):old.index(end,old.index(start))]+source[right:]
            left, right = old.index("fn operation<"),old.index("fn absolute_deadline(")
            end = source.index("fn absolute_deadline(")
            start = source.find("\nfn operation<")
            start = end if start < 0 else start + 1
            source = source[:start] + old[left:right] + source[end:]
            p.write_text(source)
        shutil.copyfile(candidate/"research/type-aware-costs/batch.rs",t/"examples/batch.rs")
        subprocess.run(["cargo","build","--release","--locked","--features","persistence","--example","batch"],cwd=t,check=True)
        subprocess.run(["cargo","build","--release","--locked","--features","persistence","--example","field"],cwd=t,check=True)
        bins[arm] = t/"target/release/examples/field"
    with (out/"hashes.txt").open("w") as f:
        for arm,binary in bins.items():
            print(arm, hashlib.sha256(binary.read_bytes()).hexdigest(),file=f)
    cases = list(itertools.product(("write","sync"),(16,4096),(False,True)))
    with (out/"windows.csv").open("w",buffering=1) as stream:
        writer = csv.writer(stream)
        writer.writerow(["round","position","arm","mode","value_bytes","ttl","count","wall_ns","cpu_ns","p99_ns","alloc","realloc","bytes","wal_bytes"])
        for r, order in enumerate(itertools.permutations(bins)):
            for mode,width,ttl in cases[r:]+cases[:r]:
                count = 4096 if mode == "sync" else 16384
                for pos,arm in enumerate(order):
                    with tempfile.TemporaryDirectory(dir=out) as db:
                        line = subprocess.check_output([bins[arm],db,mode,str(width),str(count),str(int(ttl))],text=True)
                    writer.writerow([r,pos,arm,mode,width,int(ttl),count,*map(int,line.strip().split(","))])

    with (out/"batch.csv").open("w",buffering=1) as stream:
        writer = csv.writer(stream)
        writer.writerow(["round","position","arm","keys","change","count","wall_ns"])
        cases = list(itertools.product((2,64),("permanent","mixed","keep")))
        for r, order in enumerate(itertools.permutations(bins)):
            for keys,change in cases[r:]+cases[:r]:
                count = 65536 if keys == 2 else 8192
                for pos,arm in enumerate(order):
                    with tempfile.TemporaryDirectory(dir=out) as db:
                        elapsed = int(subprocess.check_output([bins[arm].with_name("batch"),db,change,str(keys),str(count)],text=True))
                    writer.writerow([r,pos,arm,keys,change,count,elapsed])
