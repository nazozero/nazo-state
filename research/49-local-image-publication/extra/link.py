"""python3 link.py /path/to/perf/workload.rs /path/to/{arm}/build.json-parent /path/to/independent-build"""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

source, release, dest = map(Path, sys.argv[1:])
dest.mkdir(parents=True, exist_ok=True)
package = Path(__file__).resolve().parent
digest = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
driver = dest / "workload.rs"
shutil.copyfile(source, driver)
subprocess.run(["patch", "-i", str(package / "driver.patch"), "-p1"], cwd=dest, check=True)
out = {"input_driver": digest(source), "driver": digest(driver), "patch": digest(package/"driver.patch"), "arms": {}}
for arm in ["production", "encoder", "local"]:
    directory = release/arm
    manifest = json.loads((directory/"build.json").read_text())
    lib = directory/"libnazo_state.rlib"
    old = next(command for command in manifest["cmds"] if Path(command[-1]).name == "workload")
    assert old[-3].endswith("/workload.rs")
    cmd = [os.environ.get("RUSTC", old[0]), *old[1:-3], str(driver), "-o", str(dest/arm)]
    subprocess.run(cmd, check=True)
    out["arms"][arm] = {"source": manifest["inputs"], "rlib": digest(lib), "elf": digest(dest/arm),
                        "cmd": cmd, "rustc": manifest["rustc"], "deps": manifest["deps"]}
(dest/"build.json").write_text(json.dumps(out, indent=2)+"\n")
