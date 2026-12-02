"""Build both variants of F's #85 observer for each exact input checkout."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess

p = argparse.ArgumentParser()
p.add_argument("driver", type=Path)
p.add_argument("root", type=Path)
p.add_argument("arms", nargs="+")
args = p.parse_args()
results = {}
for arm in args.arms:
    src = args.root / arm
    target = src / "target"
    env = os.environ | {"CARGO_TARGET_DIR": str(target), "CARGO_INCREMENTAL": "0"}
    subprocess.run(["cargo", "+1.100.0", "build", "--offline", "--locked", "--release",
                    "-p", "nazo-state", "--lib", "-j2"], cwd=src, env=env, check=True)
    release = target / "release"
    lib = release / "libnazo_state.rlib"
    deps = sorted({f.parent for f in release.rglob("*.rlib")})
    for name, flags in [("common", []), ("count", ["--cfg", "alloc_probe"])]:
        output = args.root / (arm + "-" + name)
        cmd = ["rustc", "+1.100.0", "--edition=2024", "--crate-name", "native",
               "-Copt-level=3", "-Clto=thin", "-Ccodegen-units=1", "-Cdebuginfo=1",
               "--extern", f"nazo_state={lib}"]
        for folder in deps:
            cmd += ["-L", f"dependency={folder}"]
        subprocess.run([*cmd, *flags, str(args.driver), "-o", str(output)], check=True)
        with output.open("rb") as stream:
            results[output.name] = hashlib.file_digest(stream, "sha256").hexdigest()
print(json.dumps(results, sort_keys=True))
