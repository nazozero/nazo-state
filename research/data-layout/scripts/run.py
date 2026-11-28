#!/usr/bin/env python3
"""Run independent processes sequentially in randomized order; retain small aggregates.

Each seed chooses a different mapped layout, without an IID guarantee. --repeats repeats each exact
seed. Growth always times SIZE insertions; churn/rotate count two API operations
per iteration. Reported ns/op includes the shared loop and payload checksum.
"""

import argparse
import csv
import datetime
import hashlib
import io
import json
import math
import os
from pathlib import Path
import random
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
CSV_FIELDS = [
    "backend", "tier", "scenario", "n", "seed", "iterations", "warmup_iterations",
    "operations", "elapsed_ns", "ns_per_op", "checksum", "present", "absent",
    "expected_checksum", "initial_reserved_bytes", "reserved_bytes", "final_len",
    "overflow_len", "borrowed_len", "primary_slots", "trial_order", "repeat", "cpu",
]
DICTIONARIES = {"page", "paired", "word", "word-paired", "rank", "hashbrown", "btree"}
PAGE_BACKENDS = {"page", "paired", "word", "word-paired"}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def make_jobs(parameters):
    jobs = []
    for repeat in range(parameters["repeats"]):
        for seed in parameters["seeds"]:
            for n in parameters["sizes"]:
                for scenario in parameters["scenarios"]:
                    for backend in parameters["backends"]:
                        iterations = n if scenario == "growth" else max(parameters["minimum_iterations"], n * parameters["passes"])
                        jobs.append((backend, scenario, n, seed, iterations, n * parameters["warmup_passes"], repeat))
    random.Random(parameters["order_seed"]).shuffle(jobs)
    return jobs


def validate_row(row, job, order, cpu):
    """Reject incomplete, mismatched or corrupted rows before treating them as done."""
    if set(row) != set(CSV_FIELDS) or any(value is None for value in row.values()):
        raise ValueError(f"incomplete or unexpected CSV fields at trial {order}")
    backend, scenario, n, seed, iterations, warmup, repeat = job
    tier = "dictionary" if backend in DICTIONARIES else "engine-context" if backend == "baseline" else "concurrent-map-context"
    expected_fields = {
        "backend": backend, "tier": tier, "scenario": scenario,
        "n": n, "seed": seed, "iterations": iterations,
        "warmup_iterations": min(n, warmup) if scenario == "growth" else warmup,
        "operations": iterations * (2 if scenario in {"churn", "rotate"} else 1),
        "final_len": n, "trial_order": order, "repeat": repeat, "cpu": cpu,
        "present": iterations if scenario in {"hit", "dependent-hit", "churn", "rotate"} else 0,
        "absent": iterations if scenario in {"miss", "growth", "churn", "rotate"} else 0,
    }
    for field, expected in expected_fields.items():
        if row[field] != str(expected):
            raise ValueError(f"trial {order}: {field}={row[field]!r}, expected {expected!r}")
    if row["checksum"] != row["expected_checksum"] or not 0 <= int(row["checksum"]) < 2**64:
        raise ValueError(f"trial {order}: checksum mismatch")
    elapsed = int(row["elapsed_ns"])
    timing = float(row["ns_per_op"])
    if elapsed < 0 or not math.isfinite(timing) or abs(timing - elapsed / int(row["operations"])) > 0.00000051:
        raise ValueError(f"trial {order}: inconsistent elapsed time / operation count")
    for field in ["initial_reserved_bytes", "reserved_bytes", "overflow_len", "borrowed_len", "primary_slots"]:
        if row[field] and int(row[field]) < 0:
            raise ValueError(f"trial {order}: negative {field}")
    for field in ["overflow_len", "borrowed_len", "primary_slots"]:
        if (row[field] != "") != (backend in PAGE_BACKENDS):
            raise ValueError(f"trial {order}: unexpected page metadata {field}")


def read_validated_rows(path, jobs, cpu):
    if not path.exists() or path.stat().st_size == 0:
        return []
    with path.open("rb") as stream:
        stream.seek(-1, os.SEEK_END)
        if stream.read(1) != b"\n":
            raise ValueError(f"{path}: unfinished final CSV line; refusing to append without repair")
    rows = []
    with path.open(newline="") as stream:
        reader = csv.DictReader(stream)
        if reader.fieldnames != CSV_FIELDS:
            raise ValueError(f"{path}: unexpected or incomplete CSV header")
        for order, row in enumerate(reader):
            if order >= len(jobs):
                raise ValueError(f"{path}: more rows than planned trials")
            try:
                validate_row(row, jobs[order], order, cpu)
            except (ValueError, TypeError) as error:
                raise ValueError(f"{path}, CSV line {order + 2}: {error}; no rows were modified") from error
            rows.append(row)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/nazo-layout-research")
    parser.add_argument("--rustc", default="rustc", help="verified build compiler executable for provenance")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--backends", nargs="+", default=["page", "paired", "word", "word-paired", "rank", "hashbrown", "btree", "baseline", "papaya", "scc"])
    parser.add_argument("--scenarios", nargs="+", default=["hit", "miss", "churn", "rotate", "growth", "dependent-hit"])
    parser.add_argument("--sizes", nargs="+", type=int, default=[4096, 65536, 786432, 1048576])
    parser.add_argument("--seeds", nargs="+", type=int, default=[1, 2, 3, 4, 5])
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--minimum-iterations", type=int, default=1_000_000)
    parser.add_argument("--passes", type=int, default=4)
    parser.add_argument("--warmup-passes", type=int, default=1)
    parser.add_argument("--order-seed", type=int, default=20261129)
    parser.add_argument("--cpu", type=int, default=0)
    parser.add_argument("--timeout", type=int, default=180)
    parser.add_argument("--resume", action="store_true")
    args = parser.parse_args()
    args.binary = args.binary.resolve()
    args.output = args.output.resolve()
    if not args.binary.is_file():
        parser.error(f"build the release binary first: {args.binary}")
    if args.cpu not in os.sched_getaffinity(0):
        parser.error(f"CPU {args.cpu} is outside current affinity")
    if min(args.sizes + [args.repeats, args.minimum_iterations, args.passes]) <= 0 or args.warmup_passes < 0:
        parser.error("sizes, repeats, minimum iterations and passes must be positive")
    if args.output.exists() and not args.resume:
        parser.error("output already exists; choose another file or explicitly --resume")

    jobs = make_jobs(vars(args))
    manifest_path = args.output.with_suffix(args.output.suffix + ".manifest.json")
    parameters = {key: str(value) if isinstance(value, Path) else value for key, value in vars(args).items() if key != "resume"}
    binary_sha256 = digest(args.binary)
    compiler = subprocess.check_output([args.rustc, "-Vv"], text=True).strip()
    if not compiler.startswith("rustc 1.100.0 "):
        parser.error("this experiment requires verified Rust 1.100.0")
    repository = ROOT.parent.parent
    source_files = sorted(list((ROOT / "src").glob("*.rs")) + list((ROOT / "scripts").glob("*.py")) + [ROOT / "Cargo.toml", ROOT / "Cargo.lock"] + list((repository / "src").glob("*.rs")) + [repository / "Cargo.toml", repository / "Cargo.lock"])
    source_sha256 = {os.path.relpath(path, ROOT): digest(path) for path in source_files}
    git_commit = subprocess.check_output(["git", "-C", str(ROOT), "rev-parse", "HEAD"], text=True).strip()
    manifest = {
        "binary_sha256": binary_sha256,
        "source_sha256": source_sha256,
        "git_source_commit": git_commit,
        "compiler": compiler,
        "parameters": parameters,
        "job_count": len(jobs),
        "created_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "available_cpus": sorted(os.sched_getaffinity(0)),
        "order": "Python Random(order_seed).shuffle over repeat,seed,size,scenario,backend product",
        "memory_scope": "inline header + actual owned reserved allocations; excludes allocator metadata, inputs, RSS and peak growth memory",
        "semantics": "exact single-thread u64 dictionary; baseline and concurrent maps are explicitly separate context tiers",
        "growth_semantics": "post-construction insertion and resizing; construction is outside the timer, initial reserved allocation is reported separately",
    }
    completed = set()
    if args.resume:
        old = json.loads(manifest_path.read_text())
        if old["binary_sha256"] != binary_sha256 or old["parameters"] != parameters or old["source_sha256"] != source_sha256 or old["compiler"] != compiler:
            parser.error("resume requires identical binary, source files, compiler and arguments")
        completed = set(range(len(read_validated_rows(args.output, jobs, args.cpu))))
    else:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")

    writer = None
    with args.output.open("a" if args.resume else "x", newline="") as destination:
        for order, (backend, scenario, n, seed, iterations, warmup, repeat) in enumerate(jobs):
            if order in completed:
                continue
            if digest(args.binary) != binary_sha256:
                raise RuntimeError("benchmark binary changed after measurement freeze; refusing to mix builds")
            if {os.path.relpath(path, ROOT): digest(path) for path in source_files} != source_sha256:
                raise RuntimeError("benchmark source changed after measurement freeze; refusing to mix revisions")
            command = ["taskset", "-c", str(args.cpu), str(args.binary), backend, scenario, str(n), str(seed), str(iterations), str(warmup)]
            result = subprocess.run(command, capture_output=True, text=True, timeout=args.timeout, check=False)
            if digest(args.binary) != binary_sha256:
                raise RuntimeError("benchmark binary changed during a trial; refusing to save it")
            if {os.path.relpath(path, ROOT): digest(path) for path in source_files} != source_sha256:
                raise RuntimeError("benchmark source changed during a trial; refusing to save it")
            if result.returncode:
                print("FAILED: " + " ".join(command), file=sys.stderr)
                print(result.stderr[-8000:], file=sys.stderr)
                raise SystemExit(result.returncode)
            rows = list(csv.DictReader(io.StringIO(result.stdout)))
            if len(rows) != 1:
                raise RuntimeError(f"expected exactly one aggregate row: {command}")
            row = rows[0]
            row.update(trial_order=order, repeat=repeat, cpu=args.cpu)
            row = {key: str(value) for key, value in row.items()}
            validate_row(row, jobs[order], order, args.cpu)
            if writer is None:
                writer = csv.DictWriter(destination, fieldnames=CSV_FIELDS)
                if destination.tell() == 0:
                    writer.writeheader()
            writer.writerow(row)
            destination.flush()
            os.fsync(destination.fileno())
            if (order + 1) % 20 == 0 or order + 1 == len(jobs):
                print(f"completed {order + 1}/{len(jobs)} trials", flush=True)
    print(f"saved {args.output}")


if __name__ == "__main__":
    main()
