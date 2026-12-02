"""Build two research fixtures from seven verified production blobs; never patch a checkout."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys

here = Path(__file__).resolve().parent
source, work = map(Path, sys.argv[1:])
expected = dict(line.split() for line in (here / "base-blobs.txt").read_text().splitlines())
assert subprocess.check_output(["rustc", "--version"], text=True).split()[1] == "1.100.0"
for form in ["v1", "f12"]:
    dst = work.resolve() / form
    dst.mkdir(parents=True, exist_ok=True)
    for name, digest in expected.items():
        b = (source / name).read_bytes()
        assert hashlib.sha1(b"blob " + str(len(b)).encode() + b"\0" + b).hexdigest() == digest, name
        (dst / name).parent.mkdir(parents=True, exist_ok=True)
        (dst / name).write_bytes(b)
    if form == "f12":
        subprocess.run(["patch", "-p1", "-i", str(here / "f12.patch")], cwd=dst, check=True)
    (dst / "examples").mkdir(exist_ok=True)
    shutil.copyfile(here / "probe.rs", dst / "examples" / "probe.rs")
    subprocess.run(["cargo", "build", "--release", "--locked", "--features", "persistence", "--example", "probe"], cwd=dst, check=True)
    shutil.copyfile(dst / "target/release/examples/probe", work / ("probe-" + form))
    (work / ("probe-" + form)).chmod(0o755)
