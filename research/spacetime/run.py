#!/usr/bin/env python3
"""Run serialized, CPU-pinned component trials and retain compact aggregates."""
import argparse
import csv
import datetime
import hashlib
import itertools
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import time


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
MANIFEST = HERE / "prototype" / "Cargo.toml"
CARGO = Path.home() / ".cargo" / "bin" / "cargo"
ENGINES = ["scan", "flat", "tree", "heap"]
SCENARIOS = ["read_no_ttl", "read_ttl", "renew_extend", "renew_shorten",
             "renew_extend_lifecycle", "one_due_sweep", "sparse_sweep",
             "dense_sweep", "no_due_sweep", "renew_min_sweep"]


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def plans(smoke, trials, suite):
    cases = []
    engines = ENGINES if suite == "initial" else ["flat", "global", "tree", "heap"]
    focused_engines = ["flat", "tree", "heap"] if suite == "initial" else engines
    if smoke:
        shapes = [(256, 16, "uniform", SCENARIOS, engines),
                  (256, 16, "concentrated", SCENARIOS, engines),
                  (64, 16, "colliding", SCENARIOS, engines)]
    else:
        shapes = [
            (262_144, 256, "uniform", SCENARIOS, engines),
            (262_144, 4096, "uniform", SCENARIOS, engines),
            (1_048_576, 4096, "uniform",
             ["one_due_sweep", "sparse_sweep", "renew_min_sweep"],
             focused_engines),
            (65_536, 4096, "concentrated",
             ["one_due_sweep", "sparse_sweep", "renew_min_sweep"],
             focused_engines),
        ]
    for n, cells, partition, scenarios, engines in shapes:
        for scenario, engine, trial in itertools.product(scenarios, engines, range(trials)):
            cases.append(dict(engine=engine, scenario=scenario, n=n, cells=cells,
                              partition=partition, trial=trial,
                              seed=0x5EED + trial, ops=1024 if smoke else 1_000_000,
                              cycles=3 if smoke else (1024 if scenario == "no_due_sweep" else 16)))
    random.Random(20261129).shuffle(cases)
    return cases


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--suite", choices=["initial", "strengthened"], default="initial")
    parser.add_argument("--trials", type=int, default=5)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--cpu", type=int)
    args = parser.parse_args()
    if args.trials < 1:
        parser.error("--trials must be positive")
    args.out.mkdir(parents=True, exist_ok=True)
    if (args.out / "trials.csv").exists():
        parser.error("output already has trials.csv; choose a new directory")
    source_paths = [HERE / "prototype" / "src", HERE / "prototype" / "tests",
                    MANIFEST, HERE / "prototype" / "Cargo.lock", Path(__file__)]
    dirty = git("status", "--porcelain", "--untracked-files=all", "--",
                *(str(p.relative_to(ROOT)) for p in source_paths))
    if dirty and not args.smoke:
        parser.error("save and publish a source checkpoint before measured trials")
    subprocess.run([str(CARGO), "+1.100.0", "build", "--release", "--locked",
                    "--manifest-path", str(MANIFEST), "--bin", "spacetime-bench"], check=True)
    metadata = json.loads(subprocess.check_output(
        [str(CARGO), "+1.100.0", "metadata", "--no-deps", "--format-version", "1",
         "--manifest-path", str(MANIFEST)], text=True))
    executable = Path(metadata["target_directory"]) / "release" / "spacetime-bench"
    affinity = sorted(os.sched_getaffinity(0))
    cpu = args.cpu if args.cpu is not None else affinity[0]
    if cpu not in affinity:
        parser.error(f"CPU {cpu} is outside available affinity {affinity}")
    os.sched_setaffinity(0, {cpu})
    cases = plans(args.smoke, args.trials, args.suite)
    environment = json.loads(subprocess.check_output(
        [sys.executable, str(HERE / "capture_environment.py")], text=True))
    manifest = dict(schema=1, source_commit=git("rev-parse", "HEAD"),
                    baseline_commit="306d40af3cbf2fa591ddc7735064078ce2000903",
                    source_dirty=bool(dirty), source_status=dirty,
                    started_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                    smoke=args.smoke, suite=args.suite, trials_per_case=args.trials,
                    randomized_order_seed=20261129, selected_cpu=cpu,
                    original_affinity=affinity, case_count=len(cases),
                    executable_sha256=hashlib.sha256(executable.read_bytes()).hexdigest(),
                    environment=environment,
                    timing_contract="one child at a time; setup/warmup/validation excluded; explicit logical clock; no concurrent/persistent claim",
                    command=[sys.executable, str(Path(__file__).relative_to(ROOT)),
                             *sys.argv[1:]])
    manifest_path = args.out / "manifest.json"
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    started = time.monotonic()
    with (args.out / "trials.csv").open("w", newline="") as file:
        writer = None
        for sequence, case in enumerate(cases):
            command = [str(executable)]
            for flag, value in case.items():
                command.extend(["--" + flag, str(value)])
            result = subprocess.run(command, text=True, capture_output=True)
            if result.returncode:
                (args.out / "failure.json").write_text(json.dumps(
                    dict(sequence=sequence, case=case, command=command,
                         stdout=result.stdout, stderr=result.stderr,
                         returncode=result.returncode), indent=2) + "\n")
                raise RuntimeError(f"case {sequence} failed: {result.stderr}")
            row = json.loads(result.stdout)
            row["sequence"] = sequence
            row["sweep_ns"] = json.dumps(row["sweep_ns"], separators=(",", ":"))
            if writer is None:
                writer = csv.DictWriter(file, fieldnames=list(row), lineterminator="\n")
                writer.writeheader()
            writer.writerow(row)
            file.flush()
            if (sequence + 1) % 20 == 0 or sequence + 1 == len(cases):
                print(f"{sequence+1}/{len(cases)} trials; {time.monotonic()-started:.1f}s", flush=True)
    manifest["finished_utc"] = datetime.datetime.now(datetime.timezone.utc).isoformat()
    manifest["wall_seconds"] = time.monotonic() - started
    manifest["completed_cases"] = len(cases)
    manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")


if __name__ == "__main__":
    main()
