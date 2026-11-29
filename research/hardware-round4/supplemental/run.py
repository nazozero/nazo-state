#!/usr/bin/env python3
"""Export fixed predecessors, build/check wrappers, then run a frozen-source screen.

Only `run` performs performance measurements. `prepare` compiles and validates.
This program never classifies shared-host timings as isolated hardware evidence.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import random
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
MANIFEST = HERE / "SOURCE_MANIFEST.json"


def command(args, *, cwd=ROOT):
    return subprocess.run([str(a) for a in args], cwd=cwd, check=True, capture_output=True)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def sources():
    return {p.name: sha(p.read_bytes()) for p in sorted(HERE.iterdir())
            if p.is_file() and p.suffix in {".py", ".rs", ".json", ".md"}}


def git_head():
    return command(["git", "rev-parse", "HEAD"]).stdout.decode().strip()


def prepare(work: Path, rustc: str):
    work.mkdir(parents=True, exist_ok=True)
    version = command([rustc, "--version", "--verbose"]).stdout.decode()
    if not version.startswith("rustc 1.100.0 "):
        raise RuntimeError(f"Rust 1.100.0 required, observed {version.splitlines()[0]}")
    manifest = json.loads(MANIFEST.read_text())
    modules = []
    original_directory = work / "pinned"
    original_directory.mkdir(exist_ok=True)
    for entry in manifest["inputs"]:
        raw = command(["git", "show", f"{entry['sha']}:{entry['path']}"]).stdout
        if sha(raw) != entry["source_sha256"]:
            raise RuntimeError(f"Pinned source digest mismatch: {entry['module']}")
        original_path = original_directory / f"{entry['module']}.rs"
        original_path.write_bytes(raw)
        generated = raw
        if entry.get("wrapper"):
            generated += b"\n" + (HERE / entry["wrapper"]).read_bytes()
        path = work / f"{entry['module']}.rs"
        path.write_bytes(generated)
        assert path.read_bytes().startswith(raw)
        modules.append({**entry, "generated_sha256": sha(generated),
                        "mechanical_change": "append wrapper" if entry.get("wrapper") else "none"})
    for filename in ("driver.rs", "allocations.rs"):
        (work / filename).write_bytes((HERE / filename).read_bytes())
    binary = work / "supplemental"
    flags = ["--edition=2024", "-C", "opt-level=3", "-C", "codegen-units=1",
             "-C", "lto=off", "-C", "panic=abort"]
    build_command = [rustc, *flags, str(work / "driver.rs"), "-o", str(binary)]
    built = command(build_command)
    (work / "build.stderr").write_bytes(built.stderr)
    test_binary = work / "supplemental-tests"
    test_command = [rustc, "--edition=2024", "--test", "-C", "opt-level=1",
                    str(work / "driver.rs"), "-o", str(test_binary)]
    compiled_tests = command(test_command)
    (work / "tests-build.stderr").write_bytes(compiled_tests.stderr)
    checked = command([test_binary, "supplemental_tests", "--test-threads=1", "--nocapture"])
    (work / "tests.txt").write_bytes(checked.stdout + checked.stderr)
    validation = json.loads(command([binary, "validate"]).stdout)
    metadata = {
        "schema": 1, "phase": "source_export_build_and_correctness_only",
        "git_head_at_build": git_head(), "source_files_sha256": sources(),
        "rustc_verbose": version, "edition": "2024", "lto": "off",
        "build_command": build_command, "test_build_command": test_command,
        "modules": modules, "binary_sha256": sha(binary.read_bytes()),
        "validation": validation,
        "test_output": checked.stdout.decode(),
        "hardware_evidence": "none: prepare does not time benchmark operations",
    }
    (work / "build.json").write_text(json.dumps(metadata, indent=2) + "\n")
    print(json.dumps({"prepared": str(work), "binary_sha256": metadata["binary_sha256"],
                      "validation": validation}))


def verify_frozen(work: Path, checkpoint: str):
    resolved = command(["git", "rev-parse", f"{checkpoint}^{{commit}}"]).stdout.decode().strip()
    if len(checkpoint) != 40 or checkpoint != resolved:
        raise RuntimeError("--checkpoint must be the full 40-hex source commit")
    metadata = json.loads((work / "build.json").read_text())
    current_sources = sources()
    if current_sources != metadata["source_files_sha256"]:
        raise RuntimeError("Wrapper source changed since build; prepare again")
    for filename, expected in current_sources.items():
        relative = (HERE / filename).relative_to(ROOT)
        frozen = command(["git", "show", f"{checkpoint}:{relative}"]).stdout
        if sha(frozen) != expected:
            raise RuntimeError(f"Checkpoint source does not match build: {filename}")
    binary = work / "supplemental"
    if sha(binary.read_bytes()) != metadata["binary_sha256"]:
        raise RuntimeError("Binary hash changed since build")
    for entry in metadata["modules"]:
        if sha((work / f"{entry['module']}.rs").read_bytes()) != entry["generated_sha256"]:
            raise RuntimeError(f"Generated source changed since build: {entry['module']}")
    return metadata


def matrix():
    jobs = []
    for q in (256, 4096):
        for support in (2, q):
            for case in ("cyclic-sparse", "cyclic-direct-control"):
                jobs.append((case, q, 2048, support))
    for h in (3, 8, 16):
        for case in ("gain-family", "gain-dense-control"):
            jobs.append((case, h, 4096, 0))
    for n in (64, 4096, 65536):
        for case in ("frontier-pair", "frontier-dense", "frontier-runs"):
            jobs.append((case, n, n, 0))
    return jobs


def run_matrix(work: Path, checkpoint: str, output: Path, repetitions: int, cpu: int):
    metadata = verify_frozen(work, checkpoint)
    binary = work / "supplemental"
    affinity_before = sorted(os.sched_getaffinity(0))
    if cpu not in affinity_before:
        raise RuntimeError(f"Requested logical CPU {cpu} is outside allowed affinity {affinity_before}")
    os.sched_setaffinity(0, {cpu})
    affinity_applied = sorted(os.sched_getaffinity(0))
    if affinity_applied != [cpu]:
        raise RuntimeError("Failed to apply single-logical-CPU affinity")
    output.parent.mkdir(parents=True, exist_ok=True)
    if output.exists():
        raise RuntimeError(f"Will not overwrite existing measurement evidence: {output}")
    jobs = [(job, repeat, False) for repeat in range(repetitions) for job in matrix()]
    random.Random(0xC3242729).shuffle(jobs)
    # All timing jobs finish before all census jobs. No other process is started
    # concurrently by this runner. External resource exclusivity is unverified.
    jobs += [(job, 0, True) for job in matrix()]
    rows = []
    started = time.time_ns()
    with output.open("w") as out:
        for order, (job, repeat, census) in enumerate(jobs):
            case, scale, operations, support = job
            args = [binary, case, scale, operations, support, int(census)]
            row = json.loads(command(args).stdout)
            row.update({"repeat": repeat, "execution_order": order,
                        "pass": "allocation_census" if census else "timing",
                        "source_checkpoint": checkpoint,
                        "binary_sha256": metadata["binary_sha256"]})
            if census and row["elapsed_ns"] is not None:
                raise RuntimeError("Census must not emit timing evidence")
            rows.append(row)
            out.write(json.dumps(row, sort_keys=True) + "\n")
            out.flush()
            print(f"{order + 1}/{len(jobs)} {case} scale={scale} support={support} {row['pass']}", file=sys.stderr)
    # Every representation receives the same trace and must return the same digest.
    groups = {}
    for row in rows:
        key = (row["issue"], row["scale"], row["support_per_factor"], row["operations"])
        groups.setdefault(key, set()).add(row["checksum"])
    if any(len(values) != 1 for values in groups.values()):
        raise RuntimeError("Semantic digest disagreement between representations")
    affinity_after = sorted(os.sched_getaffinity(0))
    if affinity_after != [cpu]:
        raise RuntimeError("Logical CPU affinity changed during the screen")
    final_metadata = verify_frozen(work, checkpoint)
    if final_metadata != metadata:
        raise RuntimeError("Build provenance changed during the screen")
    provenance = {
        "schema": 1, "source_checkpoint": checkpoint, "build": metadata,
        "started_unix_ns": started, "ended_unix_ns": time.time_ns(),
        "runner": "sequential subprocesses, fixed shuffled timing order, then separate census",
        "repetitions": repetitions, "rows": len(rows), "timing_rows": repetitions * len(matrix()),
        "allocation_census_rows": len(matrix()), "output_sha256": sha(output.read_bytes()),
        "all_cross_representation_checksums_equal": True,
        "source_binary_integrity_before_and_after": True,
        "host": dict(zip(("system", "node", "release", "version", "machine"), os.uname())),
        "logical_cpu_requested": cpu,
        "logical_affinity_before": affinity_before,
        "logical_affinity_applied": affinity_applied,
        "logical_affinity_after": affinity_after,
        "subprocess_affinity": "inherited from pinned parent; no child changes affinity",
        "isolation": "unverified: no claim of physical CPU, SMT, LLC or NUMA exclusivity",
        "pmu": "all fields null; this runner does not manufacture or infer counters",
        "formal_hardware_performance_gate": "blocked",
        "limitations": [
            "Shared-host exploratory wall time; no hardware speedup claim.",
            "Throughput-only screen: per-operation latency sampling is disabled and latency fields remain null.",
            "Trace generation, constructor setup and independent oracles are outside measured operations.",
            "No prewarming pass; histories start from their defined initial state.",
            "Only the documented sequential algebraic operation contracts are compared, not complete engines.",
        ],
    }
    output.with_suffix(".provenance.json").write_text(json.dumps(provenance, indent=2) + "\n")
    with output.with_suffix(".csv").open("w", newline="") as out:
        writer = csv.DictWriter(out, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    print(json.dumps({"output": str(output), "rows": len(rows), "digest_checks_passed": True}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    build = sub.add_parser("prepare", help="export, compile and check; no performance measurements")
    build.add_argument("--work", type=Path, required=True)
    build.add_argument("--rustc", default="/home/agent/.cargo/bin/rustc")
    run = sub.add_parser("run", help="requires published/frozen full source checkpoint and coordinated timing slot")
    run.add_argument("--work", type=Path, required=True)
    run.add_argument("--checkpoint", required=True)
    run.add_argument("--output", type=Path, required=True)
    run.add_argument("--repetitions", type=int, default=3)
    run.add_argument("--cpu", type=int, default=0, help="one logical CPU, verified before/after; not physical exclusivity")
    args = parser.parse_args()
    if args.action == "prepare":
        prepare(args.work.resolve(), args.rustc)
    else:
        if args.repetitions < 1:
            parser.error("repetitions must be positive")
        run_matrix(args.work.resolve(), args.checkpoint, args.output.resolve(), args.repetitions, args.cpu)


if __name__ == "__main__":
    main()
