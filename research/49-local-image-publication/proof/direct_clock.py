"""Link public TTL probe and a per-shard-clock negative control using locked cached Rust dependencies."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("cached_release_build", type=Path)
p.add_argument("repo", type=Path)
p.add_argument("out", type=Path)
p.add_argument("arm", choices=["production", "candidate", "mutant"])
a = p.parse_args()
here = Path(__file__).resolve().parent
files = list(a.cached_release_build.rglob("*.rlib")) + list(a.cached_release_build.rglob("*.so"))
deps = [arg for path in sorted({f.parent for f in files}) for arg in ("-L", f"dependency={path}")]
def ext(names):
    args = []
    for name in names:
        (file,) = (f for f in files if f.name.startswith("lib"+name+"-") and f.suffix == ".rlib")
        args.extend(("--extern", name+"="+str(file)))
    return args
def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
out = a.out.resolve()/a.arm
out.mkdir(parents=True, exist_ok=True)
shutil.copytree(a.repo/"src",out/"src",dirs_exist_ok=True)
d=out/"src"/"durable.rs"
if a.arm=="mutant":
    before="for shard in &self.inner.shards {\n            let table = shard.0.read();"
    assert d.read_text().count(before)==1
    d.write_text(d.read_text().replace(before,before+"\n            let monotonic = Instant::now();"))
rustc=os.getenv("RUSTC","rustc")
version=subprocess.check_output([rustc,"-Vv"],text=True)
assert "release: 1.100.0" in version
cmd=[rustc,"--edition=2024","-Copt-level=0",*deps]
lib=out/"libnazo_state.rlib"
subprocess.run([*cmd,"--crate-name","nazo_state","--crate-type","rlib","--cfg",'feature="persistence"',
                *ext(["crc32fast","hashbrown","parking_lot","postcard","serde"]),out/"src/lib.rs","-o",lib],check=True)
so=out/"libclockprobe.so"
subprocess.run(["cc","-O2","-Wall","-Werror","-fPIC","-shared",here/"clock.c","-o",so],check=True)
binary=out/"ttl"
subprocess.run([*cmd,"--extern","nazo_state="+str(lib),*ext(["serde"]),"-L",f"native={out}",
                "-l","dylib=clockprobe",here/"clock.rs","-o",binary],check=True)
with tempfile.TemporaryDirectory(dir=out) as db:
    run=subprocess.run([binary,db,a.arm],check=True,text=True,capture_output=True,timeout=120,
        env=dict(os.environ,LD_PRELOAD=str(so),LD_LIBRARY_PATH=str(out)))
receipt={"arm":a.arm,"rustc":version.splitlines()[0],"inputs":{str(f.name):sha(f) for f in sorted((out/"src").glob("*.rs"))},
         "probe_rs":sha(here/"clock.rs"),"probe_c":sha(here/"clock.c"),"elf":sha(binary),
         "lock":sha(a.repo/"Cargo.lock"),"observed":json.loads(run.stdout)}
print(json.dumps(receipt,indent=2))
