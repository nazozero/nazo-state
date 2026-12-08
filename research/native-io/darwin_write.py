"""Link both embedded implementations into the same executable; exchange their crate identities in a second build."""
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import statistics
import subprocess as sp
import tempfile

import embedded_regression as study


def same_binary(tmp, swapped):
    app = tmp / ("swap" if swapped else "direct")
    app.mkdir()
    (app / "src").mkdir()
    manifest = ['[package]', 'name="host"', 'version="0.0.0"', 'edition="2024"', '[dependencies]']
    harness = []
    for index, arm in enumerate(("old", "new")):
        name = ("left", "right")[index ^ swapped]
        dep = app / name
        dep.mkdir()
        rev = study.BASE if arm == "old" else study.HEAD
        with sp.Popen(["git", "archive", rev, "src"], cwd=study.ROOT, stdout=sp.PIPE) as source:
            sp.run(["tar", "xf", "-", "-C", dep], stdin=source.stdout, check=True)
            if source.wait(): raise RuntimeError("git archive")
        # Package identity is the only intentional divergence from that revision's core package.
        toml = sp.check_output(["git", "show", rev + ":Cargo.toml"], cwd=study.ROOT, text=True)
        toml = toml.split("[profile.release]")[0].replace('name = "nazo-state"', f'name = "{name}"')
        toml = toml.replace('path = "crates/', f'path = "{study.ROOT.as_posix()}/crates/')
        (dep / "Cargo.toml").write_text(toml)
        manifest.append(f'{name}={{path="{name}", features=["persistence"]}}')
        code = (study.ROOT / "research/native-io/probe.rs").read_text().replace("use nazo_state::", f"use {name}::").replace("fn main() ->", "pub fn main() ->")
        harness.append(f"mod {arm} {{\n{code}\n}}")
    manifest += ["[profile.release]", 'lto="thin"', 'codegen-units=1', 'debug=0']
    (app / "Cargo.toml").write_text("\n".join(manifest)+"\n")
    harness.append('fn main() -> std::io::Result<()> { if std::env::var_os("NAZO_STUDY_OLD").is_some() { old::main() } else { new::main() } }')
    (app/"src/main.rs").write_text("\n".join(harness))
    shutil.copyfile(study.ROOT / "Cargo.lock", app / "Cargo.lock")
    sp.run(["cargo","build","--release","--offline"],cwd=app,check=True)
    return app / "target/release/host"


def main():
    output = study.ROOT / "native-results"
    output.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as name, (output/"darwin-write.jsonl").open("w") as f:
        tmp=Path(name)
        def record(**row):
            line=json.dumps(row,sort_keys=True)
            print(line,file=f,flush=True)
            print(line,flush=True)
        sp.run(["cargo","fetch","--locked"],cwd=study.ROOT,check=True)
        binaries=[same_binary(tmp, swap) for swap in (False,True)]
        for i,b in enumerate(binaries): record(swap=i,sha256=hashlib.sha256(b.read_bytes()).hexdigest())
        rng=random.Random(151)
        data={}
        for rnd in range(12):
            candidates=[(i,arm) for i in (0,1) for arm in ("old","new","repeat")]
            if rnd%2==0: rng.shuffle(candidates); prior=candidates
            else: candidates=prior[::-1]
            for slot,(i,arm) in enumerate(candidates):
                if arm=="old": os.environ["NAZO_STUDY_OLD"]="1"
                else: os.environ.pop("NAZO_STUDY_OLD",None)
                with tempfile.TemporaryDirectory(dir=tmp) as state:
                    row=study.measure(binaries[i],"write",32768,Path(state)/"db")
                data[rnd,i,arm]=row
                record(round=rnd,slot=slot,swap=i,arm=arm,**row)
        for i in (0,1):
            for arm,reference in (("new","old"),("repeat","new")):
                stats={}
                for field in ("wall_ns","p99_ns","cpu_ns_per_op","rss_bytes"):
                    ratios=[data[r,i,arm][field]/data[r,i,reference][field] for r in range(12)]
                    stats[field]=statistics.median(ratios)
                record(swap=i,comparison=f"{arm}/{reference}",cost_ratios=stats)


if __name__=="__main__":
    main()
