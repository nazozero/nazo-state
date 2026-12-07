"""Run the public ByteStore refill experiment on Linux release builds of independent checkouts."""
import argparse
import csv
import hashlib
import itertools
import json
import os
import platform
from pathlib import Path
import shutil
import subprocess
import tempfile


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run(*args, **kwargs):
    return subprocess.check_output(args, text=True, **kwargs).strip()


def build(tree, driver, target):
    # Each checkout is disposable. Do not overwrite an existing example.
    example = tree / "examples" / "layout_refill_probe.rs"
    if example.exists():
        raise FileExistsError(example)
    shutil.copyfile(driver, example)
    try:
        subprocess.run(
            ["cargo", "build", "--release", "--locked", "--example", example.stem],
            cwd=tree,
            env=dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS="1",
                     CARGO_PROFILE_RELEASE_DEBUG="0", CARGO_INCREMENTAL="0"),
            check=True,
        )
    finally:
        example.unlink()
    return target / "release" / "examples" / example.stem


def main():
    p = argparse.ArgumentParser()
    p.add_argument("baseline", type=Path, help="main checkout")
    p.add_argument("parent", type=Path, help="unmodified #133 head checkout")
    p.add_argument("candidate", type=Path, help="checkout containing the proposed change")
    p.add_argument("output", type=Path)
    p.add_argument("--prototype", type=Path, help="optional separate checkout with wide-key-tail.patch applied")
    p.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    p.add_argument("--keys", type=int, default=262144)
    args = p.parse_args()
    driver = Path(__file__).with_name("refill.rs")
    trees = dict(main=args.baseline.resolve(), control=args.parent.resolve(),
                 candidate=args.candidate.resolve())
    if args.prototype:
        trees["prototype"] = args.prototype.resolve()
    if len(set(trees.values())) != len(trees):
        raise ValueError("use a separate checkout for each arm")
    if args.keys <= 0 or args.keys & (args.keys - 1):
        raise ValueError("--keys must be a positive power of two")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as directory:
        bins = {arm: build(tree, driver, Path(directory) / arm) for arm, tree in trees.items()}
        metadata = {
            "keys": args.keys, "cpu": args.cpu,
            "system": platform.uname()._asdict(),
            "driver_sha256": sha256(driver),
            "trees": {arm: run("git", "rev-parse", "HEAD^{tree}", cwd=tree) for arm, tree in trees.items()},
            "revisions": {arm: run("git", "rev-parse", "HEAD", cwd=tree) for arm, tree in trees.items()},
            "tracked_diff_sha256": {arm: hashlib.sha256(subprocess.check_output(["git", "diff", "--binary", "HEAD"], cwd=tree)).hexdigest() for arm, tree in trees.items()},
            "tracked_changes": {arm: run("git", "diff", "--name-only", "HEAD", cwd=tree) for arm, tree in trees.items()},
            "rustc": {arm: run("rustc", "-Vv", cwd=tree) for arm, tree in trees.items()},
            "binaries_sha256": {arm: sha256(binary) for arm, binary in bins.items()},
        }
        args.output.with_suffix(".json").write_text(json.dumps(metadata, indent=2) + "\n")
        scenarios = ("fresh", "narrow", "wide", "alternating", "one-survivor", "no-shrink", "ttl")
        with args.output.open("w") as file:
            out = csv.writer(file)
            out.writerow(["round", "order", "scenario", "arm", "keys", "shrink_ns", "put_ns",
                          "hit_ns", "take_ns", "initial_pss_kib", "filled_pss_kib", "returned_capacity_bytes"])
            if len(trees) == 4:
                arms = list(trees)
                orders = [tuple(arms[(j + shift) % 4] for j in (0, 1, 3, 2)) for shift in range(4)]
            else:
                orders = itertools.permutations(trees)
            for i, order in enumerate(orders, 1):
                for scenario in scenarios:
                    for pos, arm in enumerate(order, 1):
                        result = run("taskset", "-c", str(args.cpu), str(bins[arm]), scenario, str(args.keys))
                        out.writerow([i, pos, scenario, arm, args.keys, *map(int, result.split(","))])
                        file.flush()


if __name__ == "__main__":
    main()
