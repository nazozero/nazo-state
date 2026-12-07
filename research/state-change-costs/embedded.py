"""Run the pinned public Rust consumer from #133 against the #135 baseline, candidate, and Kevy 7.0.0."""
import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import time
import tomllib

BASE = "7d8481a85a79b727440be9f14f019db0a92627f6"
KEVY = "577732ec11ada98a0ddb3c6d2d27e1cb7b9fb40e5a9648a16a4587ced58fc5a4"
DRIVER = Path("research/encoded-engine/continuation/evidence/adoption/embedded/driver")
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("baseline", type=Path)
parser.add_argument("candidate", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("wal_directory", type=Path)
parser.add_argument("--durable-confirm", action="store_true", help="rotate two identical baselines and the candidate on longer durable windows")
args = parser.parse_args()
baseline, candidate, output, volume = (p.resolve() for p in (
    args.baseline, args.candidate, args.output, args.wal_directory))
output.mkdir(exist_ok=True, parents=True)
volume.mkdir(exist_ok=True, parents=True)
available = sorted(os.sched_getaffinity(0))
assert len(available) >= 2, "needs at least two CPUs"
cpus = [available[0], available[-1]]

def commit(tree):
    return subprocess.check_output(["git", "-C", str(tree), "rev-parse", "HEAD", "HEAD:src",
                                    "HEAD:Cargo.lock", "HEAD:crates"], text=True).splitlines()

def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()

def cases():
    if args.durable_confirm:
        yield "write", "set", 64, 2, 131072, 1024
        yield "sync", "set", 64, 2, 8192, 128
        yield "memory", "owned", 4096, 1, 1048576, 4096
        return
    for callers in (1, 2):
        for work in ("borrow", "owned", "set", "mix80", "take-put", "atomic-incr"):
            yield "memory", work, 64, callers, 524288, 32 if work == "atomic-incr" else 32768
    yield "memory", "owned", 4096, 1, 262144, 4096
    yield "memory", "mix80", 4096, 2, 262144, 4096
    for callers in (1, 2):
        yield "write", "set", 64, callers, 16384, 1024
        yield "sync", "set", 64, callers, 1024, 128

identity = {"baseline": commit(baseline), "candidate": commit(candidate),
            "rustc": subprocess.check_output(["rustc", "-Vv"], text=True),
            "platform": platform.platform(), "cpus": cpus,
            "consumer_source": sha(baseline / DRIVER / "src/main.rs"),
            "consumer_lock": sha(baseline / DRIVER / "Cargo.lock")}
assert identity["baseline"][0] == BASE
for tree in (baseline, candidate):
    subprocess.run(["git", "-C", str(tree), "diff", "--exit-code", "HEAD", "--",
                    "src", "crates", "Cargo.toml", "Cargo.lock"], check=True)
packages = tomllib.loads((baseline / DRIVER / "Cargo.lock").read_text())["package"]
assert any(p["name"] == "kevy-embedded" and p["version"] == "7.0.0" and
           p["checksum"] == KEVY for p in packages)
identity["kevy_checksum"] = KEVY

with tempfile.TemporaryDirectory() as temp:
    scratch = Path(temp)
    for arm, tree in (("A", baseline), ("B", candidate)):
        consumer = scratch / ("consumer-" + arm)
        shutil.copytree(baseline / DRIVER, consumer)
        manifest = consumer / "Cargo.toml"
        before = manifest.read_text()
        old = 'path="/home/agent/ns133-report"'
        assert before.count(old) == 1
        manifest.write_text(before.replace(old, "path=" + json.dumps(str(tree))))
        build = scratch / ("target-" + arm)
        subprocess.run(["cargo", "build", "--release", "--locked", "--target-dir", str(build)],
                       cwd=consumer, check=True)
        binary = scratch / arm
        shutil.copy2(build / "release/embedded-adoption", binary)
        identity["executable_" + arm] = sha(binary)
    assert identity["executable_A"] != identity["executable_B"]
    identity["kevy_executable"] = "B"
    (output / "identities.json").write_text(json.dumps(identity, indent=2) + "\n")
    with (output / "windows.jsonl").open("w") as stream:
        for r in range(6 if args.durable_confirm else 4):
            for i, case in enumerate(cases()):
                mode, work, size, callers, count, rows = case
                seed = 0x33C0FFEE + r * 313
                order = list("ABK")
                start = (r + i) % 3
                order = order[start:] + order[:start]
                if (r + i) % 2:
                    order.reverse()
                if args.durable_confirm:
                    order = list(itertools.permutations(("A", "AA", "B")))[(r + i) % 6]
                for slot, arm in enumerate(order):
                    engine = "kevy" if arm == "K" else "nazo"
                    source_arm = {"K": "B", "AA": "A"}.get(arm, arm)
                    binary = scratch / source_arm
                    affinity = ",".join(str(n) for n in cpus[:callers])
                    with tempfile.TemporaryDirectory(dir=volume) as directory:
                        argv = ["taskset", "-c", affinity, str(binary), engine, mode, work,
                                *map(str, (size, callers, count, rows, seed)), directory]
                        line = subprocess.check_output(argv, text=True, timeout=180)
                    metrics = json.loads(line)
                    assert metrics["verified_rows"] == rows and metrics["ops"] == count
                    assert (metrics["reopen_ms"] is not None) == (mode != "memory")
                    metrics.update(arm=arm, round=r + 1, order=slot + 1, time=time.time(),
                                   binary=identity["executable_" + source_arm])
                    print(json.dumps(metrics, sort_keys=True), file=stream, flush=True)
