#!/usr/bin/env python3
"""Predeclared longer confirmation of the three noisy eight-worker core cases.

Run after full_study.sh, with its unchanged sources and executable. Every slow
round is retained; this adds evidence without replacing the original matrix.
"""

import argparse
import hashlib
import json
from pathlib import Path
import random
import subprocess
import time


ROUNDS = 5
MEASURED_SECONDS = 10
WARMUP_SECONDS = 1


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference", type=Path, default=Path("benchmarks/results/core.commands.json"))
    parser.add_argument("--freeze", type=Path, default=Path("benchmarks/results/full-study-freeze.json"))
    parser.add_argument("--binary", default="benchmarks/target/release/nazo-state-bench")
    parser.add_argument("--output", type=Path, default=Path("benchmarks/results/variance-confirmation.jsonl"))
    parser.add_argument("--cpus", default="0-7")
    args = parser.parse_args()
    manifest_path = args.output.with_suffix(".commands.json")
    if args.output.exists() or manifest_path.exists():
        parser.error("output or command manifest already exists; preserve it and choose another path")
    reference = json.loads(args.reference.read_text())
    freeze = json.loads(args.freeze.read_text())
    if args.cpus != reference["arguments"]["cpus"]:
        parser.error("confirmation CPU affinity must match the reference matrix")
    if sha(args.binary) != reference["binary_sha256"]:
        raise SystemExit("binary differs from the reference matrix")
    for path, digest in reference["source_files_sha256"].items():
        if sha(path) != digest:
            raise SystemExit(f"measurement source changed: {path}")
    subprocess.run(["python3", "benchmarks/scripts/verify_study.py", "check", str(args.freeze)], check=True)
    workloads = ["mixed50", "write", "incr"]
    engines = ["nazo", "kevy"]
    templates = {}
    for task in reference["tasks"]:
        if task["phase"] != "core":
            raise SystemExit("confirmation requires a core reference matrix")
        options = task["options"]
        key = (options["engine"], options["workload"])
        if options["threads"] == 8 and key[0] in engines and key[1] in workloads:
            previous = templates.get(key)
            if previous is not None and (
                {name: value for name, value in previous.items() if name != "seed"}
                != {name: value for name, value in options.items() if name != "seed"}
            ):
                raise SystemExit(f"reference rounds changed configuration for {key}")
            templates.setdefault(key, options)
    if len(templates) != len(engines) * len(workloads):
        raise SystemExit("reference matrix is missing a required case")
    tasks = []
    for round_index in range(ROUNDS):
        ordered = list(workloads)
        random.Random(20261129 + round_index).shuffle(ordered)
        for case_index, workload in enumerate(ordered):
            order = engines if (round_index + case_index) % 2 == 0 else list(reversed(engines))
            for engine in order:
                options = dict(templates[engine, workload])
                options.update(seconds=MEASURED_SECONDS, warmup=WARMUP_SECONDS, repetitions=1,
                               seed=0x4E415A4F53544154 + round_index * 100003)
                command = ["taskset", "-c", args.cpus, args.binary]
                for key, value in options.items():
                    command += ["--" + key.replace("_", "-"), str(value)]
                tasks.append(dict(phase="variance-confirmation", round=round_index,
                                  options=options, command=command))
    manifest = {key: reference[key] for key in ("source_files_sha256", "source_digest", "binary_sha256")}
    manifest.update(reason="wide three-round throughput ranges in core eight-worker mixed50/write/incr",
                    protocol=dict(rounds=ROUNDS, measured_seconds=MEASURED_SECONDS,
                                  warmup_seconds=WARMUP_SECONDS, threads=8,
                                  workloads=workloads, engines=engines, cpus=args.cpus),
                    reference_manifest=str(args.reference), reference_manifest_sha256=sha(args.reference),
                    freeze_manifest=str(args.freeze), freeze_manifest_sha256=sha(args.freeze),
                    measurement_revision=freeze["git_head"],
                    confirmation_script_sha256=sha(__file__),
                    arguments={key: str(value) if isinstance(value, Path) else value for key, value in vars(args).items()},
                    tasks=tasks)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with manifest_path.open("x") as file:
        file.write(json.dumps(manifest, indent=2) + "\n")
    started = time.monotonic()
    with args.output.open("x") as output:
        for index, task in enumerate(tasks):
            print(f"{index + 1}/{len(tasks)} confirmation round={task['round']} "
                  f"{task['options']['engine']}/{task['options']['workload']}", flush=True)
            process = subprocess.run(task["command"], text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
            decoded = []
            try:
                for line in process.stdout.splitlines():
                    row = json.loads(line)
                    if not isinstance(row, dict):
                        raise ValueError("benchmark output row is not an object")
                    row.update(study_phase=task["phase"], study_round=task["round"], study_case=index,
                               study_source_digest=reference["source_digest"],
                               study_binary_sha256=reference["binary_sha256"])
                    output.write(json.dumps(row, separators=(",", ":")) + "\n")
                    output.flush()
                    decoded.append(row)
                if process.returncode or len(decoded) != 1:
                    raise ValueError(f"command exit={process.returncode}; expected one row, found {len(decoded)}")
                row = decoded[0]
                measurement = row["measurement"]
                if row["harness_version"] != 3 or measurement["errors"] or measurement["invariant_ok"] is not True:
                    raise ValueError("recorded harness version or measurement invariant failure")
                if row["source_revision"] != freeze["git_head"]:
                    raise ValueError("reported HEAD differs from the frozen reference")
                config = row["config"]
                mismatched = [name for name, value in task["options"].items() if config.get(name) != value]
                if mismatched:
                    raise ValueError("reported configuration differs from the command: " + ", ".join(mismatched))
                if (config["mode"] != "memory" or config["hot"] is not False
                        or config["pipeline"] != 1 or config["target_rate"] is not None):
                    raise ValueError("confirmation is restricted to ordinary uniform memory operations")
            except (ValueError, KeyError, TypeError) as error:
                args.output.with_suffix(".failure.stdout.txt").write_text(process.stdout)
                args.output.with_suffix(".failure.stderr.txt").write_text(process.stderr)
                raise SystemExit(f"confirmation case {index} failed: {error}; raw output and completed rows are retained") from error
    subprocess.run(["python3", "benchmarks/scripts/verify_study.py", "check", str(args.freeze)], check=True)
    print(f"Completed {len(tasks)} confirmation measurements in {time.monotonic() - started:.1f}s", flush=True)


if __name__ == "__main__":
    main()
