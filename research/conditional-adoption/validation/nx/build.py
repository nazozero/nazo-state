"""Build the Rust NX benchmark against the supplied checkout and its locked dependencies."""
import argparse
import json
from pathlib import Path
import subprocess

p = argparse.ArgumentParser()
p.add_argument("repository", type=Path)
p.add_argument("binary", type=Path)
a = p.parse_args()
repo = a.repository.resolve()
bench = Path(__file__).resolve().with_name("bench.rs")
build = subprocess.run(["cargo", "build", "--release", "--locked", "--features", "persistence",
                        "--manifest-path", str(repo / "Cargo.toml"), "-p", "nazo-state",
                        "--message-format=json"], stdout=subprocess.PIPE, text=True, check=True)
items = [r for r in map(json.loads, build.stdout.splitlines()) if r.get("reason") == "compiler-artifact"]
rlib, = [Path(f) for r in items if r["target"]["name"]=="nazo_state" for f in r["filenames"] if f.endswith(".rlib")]
deps = {Path(f).parent for r in items for f in r["filenames"] if f.endswith((".rlib",".rmeta",".so",".dylib",".dll"))}
subprocess.run(["rustc","--edition=2024","-O","--extern",f"nazo_state={rlib}",
                *[v for d in sorted(deps) for v in ("-L",f"dependency={d}")],
                str(bench),"-o",str(a.binary.resolve())],check=True)
