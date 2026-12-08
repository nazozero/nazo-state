"""Build against the chosen checkout. Usage: python3 build_bridge.py REPO OUTPUT [--test]."""
import json
from pathlib import Path
import subprocess
import sys

repo, out = map(Path, sys.argv[1:3])
manifest = repo.resolve() / "Cargo.toml"
source = Path(__file__).resolve().with_name("guard.rs")
build = subprocess.run(["cargo", "build", "--manifest-path", str(manifest), "--release",
                        "--locked", "-p", "nazo-state", "--message-format=json"],
                       stdout=subprocess.PIPE, text=True, check=True)
artifacts = [i for i in map(json.loads, build.stdout.splitlines()) if i.get("reason") == "compiler-artifact"]
rlib, = [Path(f) for item in artifacts
         if item.get("reason") == "compiler-artifact" and item["target"]["name"] == "nazo_state"
         for f in item["filenames"] if f.endswith(".rlib")]
deps = sorted({Path(f).parent for item in artifacts for f in item["filenames"] if f.endswith((".rlib", ".rmeta"))})
include = [arg for d in deps for arg in ("-L", f"dependency={d}")]
subprocess.run(["rustc", "--edition=2024", "-O", "-A", "dead_code", "--cfg", "nazo_main",
                "--extern", f"nazo_state={rlib}", *include, str(source),
                "-o", str(out), *sys.argv[3:]], check=True)
