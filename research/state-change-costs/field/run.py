"""Compare a baseline tree to the field candidate. Run on 64-bit Linux with Rust 1.100."""
import argparse
import csv
import hashlib
import itertools
import os
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("baseline", type=Path)
parser.add_argument("output", type=Path)
parser.add_argument("wal_volume", type=Path, help="directory on the measurement filesystem")
parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
parser.add_argument("--rounds", type=int, default=6)
parser.add_argument("--candidate", type=Path, help="compare this checkout in place of the isolated patch")
parser.add_argument("--long-fields", action="store_true", help="longer Write windows for 512 KiB fields with and without TTL")
args = parser.parse_args()
source = args.baseline.resolve()
scripts = Path(__file__).resolve().parent
args.output.mkdir(exist_ok=True, parents=True)
args.wal_volume.mkdir(exist_ok=True, parents=True)
with TemporaryDirectory() as temp:
    work = Path(temp)
    binaries = {}
    for arm in ("A", "B"):
        tree = work / arm
        target = work / ("target-" + arm)
        tree.mkdir()
        engine = args.candidate.resolve() if arm == "B" and args.candidate else source
        for name in ("Cargo.lock", "Cargo.toml", "README.md"):
            shutil.copyfile(engine / name, tree / name)
        for name in ("src", "crates", "examples"):
            shutil.copytree(engine / name, tree / name)
        if arm == "B" and not args.candidate:
            subprocess.run(["git", "apply", str(scripts / "candidate.patch")], cwd=tree, check=True)
        shutil.copyfile(scripts / "probe.rs", tree / "examples" / "field_probe.rs")
        for kind, cfg in (("time", []), ("allocation", ["--", "--cfg", "count_alloc"])):
            subprocess.run(["cargo", "rustc", "--locked", "--release", "--features", "persistence",
                            "--example", "field_probe", "--target-dir", str(target), *cfg],
                           cwd=tree, check=True)
            exe = work / f"{arm}-{kind}"
            shutil.copy2(target / "release" / "examples" / "field_probe", exe)
            binaries[arm, kind] = exe
    for kind in ("time", "allocation"):
        if binaries["A", kind].read_bytes() == binaries["B", kind].read_bytes():
            raise RuntimeError(f"baseline and candidate have identical {kind} binaries")
    with (args.output / "binaries.sha256").open("w") as stream:
        for binary in binaries.values():
            print(hashlib.sha256(binary.read_bytes()).hexdigest(), binary.name, file=stream)
    os.sched_setaffinity(0, {args.cpu})
    with (args.output / "windows.csv").open("w", newline="") as stream:
        rows = csv.writer(stream)
        rows.writerow("kind,round,arm,mode,size,ttl,n,wall_ns,cpu_ns,p99_ns,alloc,realloc,requested_bytes,directory_bytes".split(","))
        for kind in (("time",) if args.long_fields else ("allocation", "time")):
            rounds = 1 if kind == "allocation" else args.rounds
            for number in range(rounds):
                order = ("A", "B") if number % 2 == 0 else ("B", "A")
                cases = itertools.product(("write", "sync"), (16, 4096, 524288), (0, 1))
                if args.long_fields:
                    order = list(itertools.permutations(("A", "AA", "B")))[number % 6]
                    cases = itertools.product(("write",), (524288,), (0, 1))
                for mode, size, ttl in cases:
                    count = 8 if kind == "allocation" else {16: 2048, 4096: 1024, 524288: 128}[size]
                    if mode == "sync":
                        count = min(count, 128)
                    if args.long_fields:
                        count = 1024
                    for arm in order:
                        with TemporaryDirectory(dir=args.wal_volume) as directory:
                            line = subprocess.check_output([binaries["A" if arm == "AA" else arm, kind], directory, mode,
                                                           str(size), str(count), str(ttl)], text=True)
                        rows.writerow([kind, number, arm, mode, size, ttl, count, *line.strip().split(",")])
                        stream.flush()
