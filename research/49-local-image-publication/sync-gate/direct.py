"""Build a probe without Cargo locks using matching 1.100.0 prebuilt dependency rlibs."""
import os
from pathlib import Path
import subprocess
import sys

src, tool, deps, out = map(Path, sys.argv[1:])
files = sorted(deps.glob("build/*/*/out/lib*.rlib"))
assert files, deps
search = [arg for d in sorted({f.parent for f in files} | {f.parent for f in deps.glob("build/*/*/out/lib*.so")})
          for arg in ("-L", "dependency=" + str(d.resolve()))]
extern = []
for name in ("crc32fast", "serde", "postcard", "hashbrown", "parking_lot"):
    matches = [f for f in files if f.name.startswith("lib"+name+"-")]
    assert len(matches) == 1, (name, matches)
    extern.extend(["--extern", name+"="+str(matches[0].resolve())])
out.mkdir(parents=True, exist_ok=True)
own = out / "libnazo_syncscope.rlib"
flags = ["rustc", "--edition=2024", "-C", "opt-level=1", "-C", "debuginfo=0", *search]
subprocess.run([*flags, "--crate-name", "nazo_syncscope", "--crate-type", "rlib",
    "--cfg", 'feature="persistence"', *extern, str(src/"src/lib.rs"), "-o", str(own)], check=True,
    env={**os.environ, "CARGO_PKG_VERSION": "0.1.0"})
subprocess.run([*flags, "--extern", "nazo_state="+str(own.resolve()), str(tool), "-o", str(out/"syncprobe")], check=True)
