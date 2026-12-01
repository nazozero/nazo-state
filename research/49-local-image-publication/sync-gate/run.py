"""Usage: python3 run.py <af3f425 source> <candidate source> <empty build dir> <db parent>"""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

probe = Path(__file__).resolve().parent
baseline, candidate, build, db_parent = map(Path, sys.argv[1:5])
build.mkdir(parents=True, exist_ok=True)
db_parent.mkdir(parents=True, exist_ok=True)
gate = (build / "gate.so").resolve()
subprocess.run(["cc", "-Wall", "-Wextra", "-O2", "-fPIC", "-shared",
                str(probe / "gate.c"), "-o", str(gate)], check=True)
results = {"rustc": subprocess.check_output(["rustc", "-V"], text=True).strip(),
           "filesystem": subprocess.check_output(["stat", "-f", "-c", "%T", db_parent], text=True).strip(),
           "sources": {}, "rows": []}
for label, source in [("baseline", baseline), ("candidate", candidate)]:
    tree = build / label
    tree.mkdir(exist_ok=True)
    for name in ["Cargo.toml", "Cargo.lock"]:
        shutil.copy(source / name, tree / name)
    shutil.copytree(source / "src", tree / "src", dirs_exist_ok=True)
    results["sources"][label] = {
        n: hashlib.sha256((tree/"src"/n).read_bytes()).hexdigest()
        for n in ["commit.rs", "durable.rs", "journal.rs"]
    }
    binaries = tree / "src/bin"
    binaries.mkdir(exist_ok=True)
    shutil.copy(probe / "probe.rs", binaries / "syncprobe.rs")
    env = {**os.environ, "CARGO_TARGET_DIR": str((tree/"target").resolve())}
    if os.environ.get("SYNC_DEPS"):
        subprocess.run([sys.executable, str(probe/"direct.py"), str(tree), str(binaries/"syncprobe.rs"), os.environ["SYNC_DEPS"], str(tree/"target/debug")], check=True)
    else:
        subprocess.run(["cargo", "build", "--manifest-path", str(tree/"Cargo.toml"), "--locked",
                    "--features", "persistence", "--bin", "syncprobe"], env=env, check=True)
    for repeat in range(1, 4):
        for op in ["read", "write"]:
            with tempfile.TemporaryDirectory(dir=db_parent) as tmp:
                path = Path(tmp).resolve()
                release = path / "release"
                os.mkfifo(release)
                proc = subprocess.run([tree/"target/debug/syncprobe", path/"db", op], check=True,
                    capture_output=True, text=True, timeout=30,
                    env={**env, "LD_PRELOAD": str(gate), "SYNC_ENTERED": str(path/"entered"), "SYNC_RELEASE": str(release)})
                fields = re.fullmatch(r"gate=(\d+) attempted=(\d+) window_ms=(\d+) before=(\d+) after=(\d+) reopened=(\[.*\])\n", proc.stdout)
                assert fields, proc.stdout
                gated, attempted, window, before, after = map(int, fields.groups()[:5])
                results["rows"].append(dict(engine=label, repeat=repeat, op=op, gate=gated,
                    attempted=attempted, window_ms=window, before=before, after=after,
                    reopened=json.loads(fields[6])))
print(json.dumps(results, indent=2))
