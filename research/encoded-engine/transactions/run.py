"""Rebuild measured states from Git objects and run a balanced three-process panel."""
import argparse
import csv
import gzip
from hashlib import sha256
from itertools import permutations
import json
import os
from pathlib import Path
import shutil
from statistics import median
import subprocess
import tarfile
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
NATIVE = "fa058c811984f910eafbca410b28c033d760a0de"
PREVIOUS = "fee2003fc663f3c221e22a3b6ad92fb07f5ec98b"
FINAL = "5e49b5da09e232fb1aa0c06249a4068d8bfd60f3"
SOURCES = {
    "main": (NATIVE, None),
    "before": (PREVIOUS, None),
    "pair": (PREVIOUS, "route-only.patch.gz"),
    "merged": (PREVIOUS, "fixed-array.patch.gz"),
    "adopted": (FINAL, None),
}
HEADER = ["round", "arm", "phase", "transactions", "wall_ns", "pss_kib",
          "p95_ns", "p99_ns", "p999_ns", "process_cpu_ns", "latency_samples"]
MANIFEST = """[package]
name="txbench"
version="0.1.0"
edition="2024"
[workspace]
[dependencies]
nazo-state={path=PATH}
[profile.release]
lto="thin"
codegen-units=1
[lints.rust]
unexpected_cfgs={level="warn",check-cfg=['cfg(baseline)']}
"""


def build(work, arm, driver):
    commit, patch = SOURCES[arm]
    root = work / arm / "store"
    project = work / arm / "driver"
    root.mkdir(parents=True)
    (project / "src").mkdir(parents=True)
    command = ["git", "archive", commit, "Cargo.toml", "Cargo.lock", "README.md", "src", "crates", "tests"]
    with subprocess.Popen(command, cwd=REPO, stdout=subprocess.PIPE) as git:
        with tarfile.open(fileobj=git.stdout, mode="r|") as stream:
            stream.extractall(root, filter="data")
        if git.wait():
            raise RuntimeError(f"git archive failed for {commit}")
    if patch:
        subprocess.run(["git", "apply", "-"], cwd=root, check=True,
                       input=gzip.decompress((HERE / patch).read_bytes()))
    (project / "src/main.rs").write_text(driver)
    shutil.copyfile(root / "Cargo.lock", project / "Cargo.lock")
    (project / "Cargo.toml").write_text(MANIFEST.replace("PATH", json.dumps(str(root))))
    command = ["cargo", "rustc", "--offline", "--release", "--"]
    if arm == "main":
        command.extend(["--cfg", "baseline"])
    target = work / "target"
    subprocess.run(command, cwd=project, env={**os.environ, "CARGO_TARGET_DIR": str(target)}, check=True)
    exe = work / f"txbench-{arm}"
    shutil.copy2(target / "release/txbench", exe)
    return exe


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    p.add_argument("--arms", nargs=3, choices=SOURCES, default=["main", "before", "adopted"])
    p.add_argument("--shards", type=int, choices=[1, 256], default=256)
    p.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    args = p.parse_args()
    if len(set(args.arms)) != 3:
        p.error("choose three distinct arms")
    driver = (HERE.parent / "embedded.rs").read_text()
    if args.shards == 1:
        start = driver.index('if mode == "tx2"')
        end = driver.index('if mode == "record"', start)
        fragment = driver[start:end].replace("with_shards(0, 256)", "with_shards(0, 1)").replace(
            "ByteStore::new(256)", "ByteStore::new(1)")
        driver = driver[:start] + fragment + driver[end:]
    wall = {arm: [] for arm in args.arms}
    with tempfile.TemporaryDirectory(dir=os.environ.get("NAZO_BENCH_WORK")) as tmp:
        work = Path(tmp)
        bins = {arm: build(work, arm, driver) for arm in args.arms}
        receipt = {
            "git_objects_and_patches": {a: SOURCES[a] for a in args.arms},
            "binary_sha256": {a: sha256(b.read_bytes()).hexdigest() for a, b in bins.items()},
            "driver_sha256": sha256(driver.encode()).hexdigest(),
            "rustc": subprocess.check_output(["rustc", "-Vv"], text=True),
            "cpu": args.cpu, "shards": args.shards, "transactions_per_process": 524288,
        }
        with args.output.open("w", newline="") as out:
            writer = csv.writer(out, lineterminator="\n")
            writer.writerow(HEADER)
            for rnd, order in enumerate(permutations(args.arms)):
                for arm in order:
                    raw = subprocess.check_output(
                        ["taskset", "-c", str(args.cpu), str(bins[arm]), "tx2", "524288"], text=True)
                    row, = csv.reader([raw.strip()])
                    writer.writerow([rnd, arm, *row])
                    wall[arm].append(int(row[2]))
        ref = wall[args.arms[0]]
        receipt["paired_wall_median"] = {a: median(x / y for x, y in zip(t, ref)) for a, t in wall.items()}
        args.output.with_suffix(".json").write_text(json.dumps(receipt, indent=2) + "\n")


if __name__ == "__main__":
    main()
