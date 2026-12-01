"""Link af3f425 production, encoder-only and local-image arms against the same locked release crates."""
import argparse, hashlib, json, os, subprocess
from pathlib import Path
p=argparse.ArgumentParser(description=__doc__)
p.add_argument("cached_release_build",type=Path,help="release/build tree from cargo 1.100.0 for af3f425 --release --locked --features persistence")
p.add_argument("source_root",type=Path,help="contains production/ encoder/ local/ with Cargo.lock and src")
p.add_argument("out",type=Path);p.add_argument("arms",nargs="+",choices=["production","encoder","local"])
a=p.parse_args();a.out.mkdir(exist_ok=True,parents=True)
here=Path(__file__).resolve().parent
cache=a.cached_release_build.resolve()
files=[f for f in cache.rglob("*") if f.suffix in {".rlib",".so"}]
dirs=sorted({f.parent for f in files})
deps=[flag for d in dirs for flag in ["-L",f"dependency={d}"]]
def package(name):
    found=[f for f in files if f.name.startswith("lib"+name+"-") and f.suffix==".rlib"]
    assert len(found)==1,(name,found)
    return str(found[0])
def external(names):
    return [flag for name in names for flag in ["--extern",name+"="+package(name)]]
def sha(f):return hashlib.sha256(f.read_bytes()).hexdigest()
rustc=os.environ.get("RUSTC","rustc")
version=subprocess.check_output([rustc,"-vV"],text=True)
assert "release: 1.100.0" in version
base=[rustc,"--edition=2024","-Copt-level=3","-Cdebuginfo=1","-Ccodegen-units=1","-Cembed-bitcode=yes",*deps]
for arm in a.arms:
    tree=(a.source_root/arm).resolve()
    directory=a.out/arm;directory.mkdir(exist_ok=True,parents=True)
    lib=directory/"libnazo_state.rlib"
    src=tree/"src"
    cmds=[[ *base,"--crate-name","nazo_state","--crate-type","rlib","--cfg",'feature="persistence"',*external(["crc32fast","hashbrown","parking_lot","postcard","serde"]),src/"lib.rs","-o",lib]]
    for executable,source in [("workload",here/"workload.rs"),("cut",here.parent/"physical"/"cut.rs")]:
        if executable=="cut" and arm!="local":continue
        cmds.append([*base,"-Clto=thin","--extern","nazo_state="+str(lib),*external(["serde"]),
                     source,"-o",directory/executable])
    for cmd in cmds:subprocess.run(cmd,check=True)
    (directory/"build.json").write_text(json.dumps(dict(rustc=version,
        inputs={str(f.relative_to(tree)):sha(f) for f in [tree/"Cargo.lock",*sorted(src.glob("*.rs"))]},
        deps={f.name:sha(f) for f in files if f.suffix==".so" or not f.name.startswith("libnazo_state-")},
        cmds=[list(map(str,c)) for c in cmds],elf={f.name:sha(f) for f in directory.iterdir() if f.name in {"cut","workload"}}),indent=2)+"\n")
