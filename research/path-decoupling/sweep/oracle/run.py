import argparse
from pathlib import Path
import subprocess

p = argparse.ArgumentParser()
p.add_argument("build", type=Path, help="Cargo target debug or release directory")
p.add_argument("output", type=Path)
p.add_argument("--expect-skip", action="store_true")
args = p.parse_args()
here = Path(__file__).resolve().parent
source = here / "check.rs"
binary = args.output.resolve().parent / "check"
dirs = {p.parent for pattern in ("*.rlib","*.so","*.rmeta") for p in args.build.rglob(pattern)}
libs = [p for d in dirs for p in d.glob("libnazo_state-*.rlib")]
assert len(libs) == 1, libs
cmd = ["rustc","--edition","2024",str(source),"--extern",f"nazo_state={libs[0]}","-o",str(binary)]
for d in sorted(dirs):
    cmd.extend(["-L",f"dependency={d}"])
subprocess.run(cmd,check=True)
with args.output.open("w") as f:
    subprocess.run([str(binary)] + (["--expect-skip"] if args.expect_skip else []),stdout=f,check=True)
