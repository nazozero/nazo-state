"""Build the four real ByteStore implementations, then run balanced fresh processes."""
import argparse
import csv
import gzip
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
BASE = "fa058c811984f910eafbca410b28c033d760a0de"
TREE = "5e49b5da09e232fb1aa0c06249a4068d8bfd60f3"
ARMS = ("main", "current", "pool20", "pool24")
# Williams design balances positions and immediate predecessors in four rounds.
ORDERS = ((0, 1, 3, 2), (1, 2, 0, 3), (2, 3, 1, 0), (3, 0, 2, 1))
CASES = ("uniform", "growth", "mixed", "holes")


def build(work, arm, lazy, driver="bench.rs"):
    root = work / arm / "store"
    project = work / arm / "runner"
    root.mkdir(parents=True)
    (project / "src").mkdir(parents=True)
    tree = BASE if arm == "main" else TREE
    files = ["Cargo.lock", "Cargo.toml", "README.md", "src", "crates"]
    with subprocess.Popen(["git", "archive", tree, *files], cwd=REPO, stdout=subprocess.PIPE) as proc:
        with tarfile.open(fileobj=proc.stdout, mode="r|") as archive:
            archive.extractall(root, filter="data")
        if proc.wait():
            raise RuntimeError(f"git archive failed for {tree}")
    if arm in ("pool20", "pool24"):
        source = (HERE / "compact.rs").read_text()
        module = root / "src/byte_memory/table/compact.rs"
        module.write_text(source)
        if lazy:
            subprocess.run(["git", "apply", "-"], cwd=root, check=True,
                           input=gzip.decompress((HERE / "lazy-deadline.patch.gz").read_bytes()))
        if arm == "pool24":
            module.write_text(module.read_text().replace("const PAYLOAD: usize = 16;", "const PAYLOAD: usize = 20;"))
    shutil.copyfile(HERE / driver, project / "src/main.rs")
    shutil.copyfile(root / "Cargo.lock", project / "Cargo.lock")
    (project / "Cargo.toml").write_text(
        '[package]\nname="pooled-row-study"\nversion="0.1.0"\nedition="2024"\n[workspace]\n'
        f'[dependencies]\nnazo-state={{path={json.dumps(str(root))}}}\n'
        '[profile.release]\nlto="thin"\ncodegen-units=1\n')
    target = Path(os.environ.get("CARGO_TARGET_DIR", work / "target")).resolve()
    subprocess.run(["cargo", "build", "--offline", "--release"], cwd=project,
                   env={**os.environ, "CARGO_TARGET_DIR": str(target)}, check=True)
    binary = work / arm / "experiment"
    shutil.copy2(target / "release/pooled-row-study", binary)
    return binary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    parser.add_argument("--rows", type=int, default=262144)
    parser.add_argument("--lazy-deadline", action="store_true")
    args = parser.parse_args()
    if args.rows < 128 or args.rows & (args.rows - 1):
        parser.error("rows must be a power of two, at least 128")
    receipt = {"main": BASE, "current_tree": TREE, "rows": args.rows, "cpu": args.cpu,
               "compiler": subprocess.check_output(["rustc", "-Vv"], text=True),
               "replacement_sha256": sha256((HERE / "compact.rs").read_bytes()).hexdigest(),
               "driver_sha256": sha256((HERE / "bench.rs").read_bytes()).hexdigest()}
    if args.lazy_deadline:
        receipt["lazy_patch_sha256"] = sha256((HERE / "lazy-deadline.patch.gz").read_bytes()).hexdigest()
    with tempfile.TemporaryDirectory(dir=os.environ.get("NAZO_BENCH_WORK")) as tmp:
        binaries = {arm: build(Path(tmp), arm, args.lazy_deadline) for arm in ARMS}
        receipt["binary_sha256"] = {a: sha256(p.read_bytes()).hexdigest() for a, p in binaries.items()}
        with args.output.open("w", newline="") as out:
            w = csv.writer(out, lineterminator="\n")
            w.writerow(["round", "arm", "case", "phase", "wall_ns", "cpu_ns", "pss_kib", "checksum"])
            for rnd, order in enumerate(ORDERS):
                for case in CASES:
                    for index in order:
                        arm = ARMS[index]
                        raw = subprocess.check_output(["taskset", "-c", str(args.cpu), str(binaries[arm]),
                                                       case, str(args.rows)], text=True)
                        for row in csv.reader(raw.splitlines()):
                            w.writerow([rnd, arm, case, *row])
                        out.flush()
    args.output.with_suffix(".json").write_text(json.dumps(receipt, indent=2) + "\n")


if __name__ == "__main__":
    main()
