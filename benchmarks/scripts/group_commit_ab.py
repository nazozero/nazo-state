#!/usr/bin/env python3
"""Compare serial and grouped WAL implementations with the SAME corrected harness.

The serial source is a source-only snapshot of an immutable historical commit,
not the superseded v1 workload generator. Build both before measuring; never replace a running binary.
Run from the repository root after building the current release benchmark.
"""

import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile


BASELINE = "caf11041553edebd95e73bc92c80aa8843f729d0"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", default="benchmarks/results/group-commit-ab.jsonl")
    parser.add_argument("--binary", default="benchmarks/target/release/nazo-state-bench")
    parser.add_argument("--build-directory")
    parser.add_argument("--directory", default="benchmarks/work")
    parser.add_argument("--cpus", default="0-7")
    parser.add_argument("--seconds", type=float, default=3)
    parser.add_argument("--warmup", type=float, default=0.5)
    parser.add_argument("--rounds", type=int, default=3)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    build = Path(args.build_directory or tempfile.mkdtemp(prefix="nazo-serial-baseline-")).resolve()
    core, harness = build / "core", build / "benchmarks"
    core.mkdir(parents=True, exist_ok=True)
    harness.mkdir(parents=True, exist_ok=True)
    baseline = root / "benchmarks/baselines/serial-sync"
    for source in [baseline / "Cargo.toml", baseline / "Cargo.lock", *sorted((baseline / "src").glob("*.rs"))]:
        if not source.is_file():
            continue
        destination = core / source.relative_to(baseline)
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, destination)
    shutil.copytree(root / "benchmarks/src", harness / "src", dirs_exist_ok=True)
    for name in ("Cargo.lock", "build.rs"):
        shutil.copy2(root / "benchmarks" / name, harness / name)
    manifest = (root / "benchmarks/Cargo.toml").read_text()
    manifest = manifest.replace('[package]\n', '[package]\nautobins = false\n', 1)
    manifest = manifest.replace('path = ".."', 'path = "../core"')
    manifest += '\n[[bin]]\nname = "nazo-state-serial-bench"\npath = "src/main.rs"\n'
    (harness / "Cargo.toml").write_text(manifest)
    target = (root / "benchmarks/target").resolve()
    build_command = ["cargo", "build", "--release", "--locked", "--manifest-path", str(harness / "Cargo.toml"),
                     "--target-dir", str(target), "--bin", "nazo-state-serial-bench"]
    subprocess.run(build_command, cwd=root, check=True)
    binaries = {"serial": target / "release/nazo-state-serial-bench", "group": Path(args.binary).resolve()}
    output = Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    source_files = [root / "Cargo.toml", root / "Cargo.lock"] + sorted((root / "src").glob("*.rs"))
    source_files += [root / "benchmarks" / n for n in ("Cargo.toml", "Cargo.lock", "build.rs")]
    source_files += sorted((root / "benchmarks/src").rglob("*.rs"))
    metadata = {
        "baseline_commit": BASELINE,
        "baseline_kind": "one mutex and sync per append; exact published source",
        "harness_kind": "identical current corrected harness sources (version >= 2) for both implementations",
        "source_files_sha256": {str(p.relative_to(root)): sha(p) for p in source_files},
        "baseline_files_sha256": {str(p.relative_to(core)): sha(p) for p in core.rglob("*") if p.is_file()},
        "binary_sha256": {name: sha(path) for name, path in binaries.items()},
        "arguments": vars(args), "build_command": build_command, "tasks": [],
    }
    for round_index in range(args.rounds):
        for workload in ("write", "churn", "incr"):
            for threads in (1, 8):
                order = ("serial", "group") if (round_index + threads) % 2 else ("group", "serial")
                for implementation in order:
                    command = [str(binaries[implementation]), "--engine", "nazo", "--mode", "durable", "--workload", workload,
                               "--threads", str(threads), "--shards", "1024", "--keys", "1024", "--payload", "64",
                               "--seconds", str(args.seconds), "--warmup", str(args.warmup), "--repetitions", "1",
                               "--sample-every", "1", "--ttl-ms", "20", "--maintenance-ms", "100",
                               "--seed", str(0x4E415A4F53544154 + round_index * 100003), "--directory", args.directory]
                    if args.cpus:
                        command = ["taskset", "-c", args.cpus] + command
                    metadata["tasks"].append(dict(implementation=implementation, round=round_index, command=command))
    output.with_suffix(".commands.json").write_text(json.dumps(metadata, indent=2) + "\n")
    with output.open("w") as stream:
        for index, task in enumerate(metadata["tasks"]):
            print(f"{index + 1}/{len(metadata['tasks'])} {task['implementation']} " + " ".join(task["command"][-24:]), flush=True)
            process = subprocess.run(task["command"], cwd=root, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            for line in process.stdout.splitlines():
                row = json.loads(line)
                row["ab_implementation"] = task["implementation"]
                row["ab_round"] = task["round"]
                row["ab_baseline_commit"] = BASELINE
                row["ab_binary_sha256"] = metadata["binary_sha256"][task["implementation"]]
                stream.write(json.dumps(row, separators=(",", ":")) + "\n")
                stream.flush()
                if row.get("harness_version", 0) < 2 or row["measurement"]["errors"] or not row["measurement"]["invariant_ok"]:
                    raise SystemExit("invalid A/B measurement; failed row preserved")
            if process.returncode or not process.stdout.strip():
                output.with_suffix(".failure.txt").write_text(process.stderr)
                raise SystemExit(process.returncode or 1)


if __name__ == "__main__":
    main()
