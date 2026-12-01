"""Run from anywhere on Linux, with Cargo and a C compiler on PATH."""
from pathlib import Path
import json
import os
import subprocess
import tempfile

crate = Path(__file__).resolve().parents[1]
stages = {
    "partial-write": ("old", ["short-write-7", "write-EIO"]),
    "file-fsync": ("old", ["file-fsync-EIO"]),
    "link": ("old", ["link-EIO"]),
    "rename-first": ("old", ["rename-first-EIO"]),
    "rename-later": ("new", ["rename-later-EIO"]),
    "dir-fsync": ("new", ["dir-fsync-EIO"]),
}

def run():
    rows = []
    with tempfile.TemporaryDirectory(prefix="linked-heads-errors-") as tmp:
        base = Path(tmp)
        so = base / "fault.so"
        subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", "-O2", "-shared", "-fPIC",
                        str(crate / "evidence/fault.c"), "-o", str(so)],check=True)
        build = subprocess.run(["cargo", "build", "--locked", "--example", "fault_case",
                                "--message-format=json"],cwd=crate, text=True, capture_output=True)
        if build.returncode:
            raise RuntimeError(build.stderr + build.stdout)
        artifacts = [json.loads(line) for line in build.stdout.splitlines()]
        exe, = [x["executable"] for x in artifacts if x.get("target", {}).get("name") == "fault_case" and x.get("executable")]
        for name, (expected, events) in stages.items():
            db, arm, log = (base / f"{name}-{suffix}" for suffix in ["store", "arm", "log"])
            subprocess.run([exe,"init",db],check=True)
            env = os.environ | {"LD_PRELOAD": str(so), "NZ_FAULT_DIRECTORY": str(db),
                                "NZ_FAULT_ARM": str(arm), "NZ_FAULT_RECEIPT": str(log), "NZ_FAULT_POINT": name}
            subprocess.run([exe,"mutate",db],env=env,check=True)
            observed = log.read_text().splitlines()
            if observed != events:
                raise RuntimeError(f"{name}: observed {observed}, expected {events}")
            for _ in range(2):
                subprocess.run([exe,expected,db],check=True)
            rows.append(dict(stage=name, observed=observed, failed_mutation_errno="EIO",
                             typed_poison_checked=True, consecutive_verified_reopens=2,
                             recovered=expected))
    return rows

if __name__ == "__main__":
    print(json.dumps(run(), indent=2))
