"""Build against an already-built release server's exact rlib and libc."""
from pathlib import Path
import subprocess
import sys

release = Path(sys.argv[1]).resolve()
source = Path(__file__).with_name("bench.rs")
libs = sorted(release.rglob("*.rlib"))
flags = []
for name in ("nazo_state", "libc"):
    [lib] = [p for p in libs if p.name.startswith(f"lib{name}-")]
    flags += ["--extern", f"{name}={lib}"]
for parent in sorted({p.parent for p in libs + list(release.rglob("*.so"))}):
    flags += ["-L", f"dependency={parent}"]
subprocess.run(["rustc", "--edition=2024", "-C", "opt-level=3", "-C", "codegen-units=1",
                source, *flags, "-o", sys.argv[2]], check=True)
