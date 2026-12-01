#!/usr/bin/env python3
"""Run alternating pairs of full public-API lifecycles on one Linux filesystem."""

import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import sys
import tempfile
import time

CASES = ("small", "boundary", "large", "ttl", "mixed", "read-only")
ARMS = ("baseline", "candidate")
PHASE_HEADER = ("phase", "index", "wall_ns", "cpu_ns", "wal_bytes", "wal_alloc_bytes")
IO_FIELDS = ("rchar", "wchar", "syscr", "syscw", "read_bytes", "write_bytes", "cancelled_write_bytes")
RUN_ID = ("case", "rep", "arm", "position")
RUN_METRICS = (
    "wall_ns", "cpu_ns", "user_ns", "system_ns", "maxrss_kib", "minor_faults",
    "major_faults", "input_blocks", "output_blocks", "voluntary_switches",
    "involuntary_switches", "final_files", "final_file_bytes", "final_alloc_bytes",
    *IO_FIELDS,
)


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    for arm in ARMS:
        parser.add_argument("--" + arm, type=Path, required=True)
    parser.add_argument("--work-dir", required=True, type=Path, help="parent directory on the filesystem to measure")
    parser.add_argument("--output-dir", required=True, type=Path, help="empty or new results directory")
    parser.add_argument("--reps", type=int, default=5)
    parser.add_argument("--cases", default=",".join(CASES), help="comma-separated names in execution order")
    args = parser.parse_args()
    args.cases = args.cases.split(",")
    if args.reps < 1 or len(set(args.cases)) != len(args.cases) or any(c not in CASES for c in args.cases):
        parser.error("--reps must be positive and --cases must contain unique known names")
    return args


def volume_usage(dataset):
    files = [p.stat() for p in dataset.rglob("*") if p.is_file()]
    return {"final_files": len(files), "final_file_bytes": sum(f.st_size for f in files),
            "final_alloc_bytes": sum(f.st_blocks * 512 for f in files)}


def binary_metadata(path):
    with path.open("rb") as source:
        return {"path": str(path), "sha256": hashlib.file_digest(source, "sha256").hexdigest()}


def process(binary, dataset, case, phase_file):
    arguments = [str(binary), str(dataset), case, str(phase_file)]
    with phase_file.with_suffix(".log").open("w") as log:
        actions = [(os.POSIX_SPAWN_DUP2, log.fileno(), fd) for fd in (1, 2)]
        start = time.monotonic_ns()
        pid = os.posix_spawn(arguments[0], arguments, os.environ, file_actions=actions)
        os.waitid(os.P_PID, pid, os.WEXITED | os.WNOWAIT)
        elapsed = time.monotonic_ns() - start
        proc_io = {}
        proc_io_status = "ok"
        try:
            for line in Path(f"/proc/{pid}/io").read_text().splitlines():
                name, value = line.split(":", 1)
                if name in IO_FIELDS:
                    proc_io[name] = int(value)
        except OSError as error:
            proc_io_status = f"{type(error).__name__}:{error.errno}"
        finally:
            _, status, usage = os.wait4(pid, 0)
    user = round(usage.ru_utime * 1e9)
    system = round(usage.ru_stime * 1e9)
    return {
        "exit": os.waitstatus_to_exitcode(status), "proc_io_status": proc_io_status,
        "wall_ns": elapsed, "user_ns": user, "system_ns": system, "cpu_ns": user + system,
        "maxrss_kib": usage.ru_maxrss, "minor_faults": usage.ru_minflt,
        "major_faults": usage.ru_majflt, "input_blocks": usage.ru_inblock,
        "output_blocks": usage.ru_oublock, "voluntary_switches": usage.ru_nvcsw,
        "involuntary_switches": usage.ru_nivcsw, **proc_io, **volume_usage(dataset),
    }


def phase_totals(phase_file, writer, identity):
    totals = {}
    with phase_file.open(newline="") as source:
        reader = csv.DictReader(source)
        if tuple(reader.fieldnames or ()) != PHASE_HEADER:
            raise ValueError(f"{phase_file} has invalid header {reader.fieldnames}")
        for row in reader:
            writer.writerow({**identity, **row})
            stage = totals.setdefault(row["phase"], {"calls": 0, "wall_ns": 0, "cpu_ns": 0,
                                                     "wal_bytes_observed_max": 0, "wal_alloc_bytes_observed_max": 0})
            stage["calls"] += 1
            stage["wall_ns"] += int(row["wall_ns"])
            stage["cpu_ns"] += int(row["cpu_ns"])
            for name in ("wal_bytes", "wal_alloc_bytes"):
                key = name + "_observed_max"
                if row[name]:
                    stage[key] = max(stage[key], int(row[name]))
    if not totals:
        raise ValueError(f"{phase_file} contains no phase rows")
    return totals


def paired_summary(results, cases, reps, output):
    fields = ["case", "phase", "metric", "pairs", "baseline_median", "candidate_median",
              "ratio_pairs", "paired_candidate_over_baseline_median", "paired_ratio_min", "paired_ratio_max"]
    with output.open("w", newline="") as dest:
        writer = csv.DictWriter(dest, fieldnames=fields)
        writer.writeheader()
        for case in cases:
            pairs = [(results[(case, r, "baseline")], results[(case, r, "candidate")])
                     for r in range(1, reps + 1)]
            stages = sorted({s for pair in pairs for arm in pair for s in arm})
            for stage in stages:
                metrics = sorted({k for pair in pairs for arm in pair for k in arm.get(stage, {})})
                for metric in metrics:
                    values = [(a[stage][metric], b[stage][metric]) for a, b in pairs
                              if metric in a.get(stage, {}) and metric in b.get(stage, {})]
                    if not values:
                        continue
                    ratios = [c / b for b, c in values if b > 0]
                    writer.writerow(dict(zip(fields, [
                        case, stage, metric, len(values), statistics.median(b for b, _ in values),
                        statistics.median(c for _, c in values), len(ratios),
                        statistics.median(ratios) if ratios else "", min(ratios) if ratios else "",
                        max(ratios) if ratios else "",
                    ])))


def main():
    args = parse_args()
    binaries = {a: getattr(args, a).resolve(strict=True) for a in ARMS}
    output = args.output_dir.resolve()
    output.mkdir(parents=True, exist_ok=True)
    if any(output.iterdir()):
        raise SystemExit(f"results directory is nonempty: {output}")
    work = args.work_dir.resolve()
    work.mkdir(parents=True, exist_ok=True)
    phases = output / "phases"
    phases.mkdir()
    metadata = {
        "command": sys.argv, "kernel": platform.uname()._asdict(), "work_dir": str(work),
        "work_device": os.stat(work).st_dev, "cpu_affinity": sorted(os.sched_getaffinity(0)),
        "binaries": {arm: binary_metadata(path) for arm, path in binaries.items()},
        "design": "Within each case alternate which binary leads successive pairs, offset by case index. One child at a time; full lifecycle; no retry.",
        "metrics": "wall: spawn to child exit observed by waitid; CPU/RSS/block counters: Linux wait4; proc_io: endpoint /proc/PID/io if readable (otherwise blank); final files: stat sizes after successful or failed exit. Phase times sum per run, WAL lengths are observed maxima across phase rows and omit temporary files. Ratios are medians of within-pair ratios with positive baseline. No tail pooling.",
    }
    (output / "run.json").write_text(json.dumps(metadata, indent=2) + "\n")
    results = {}
    with (output / "process.csv").open("w", newline="") as processes, (output / "phases.csv").open("w", newline="") as phases_csv:
        raw = csv.DictWriter(processes, fieldnames=[*RUN_ID, "exit", "proc_io_status", *RUN_METRICS])
        combined = csv.DictWriter(phases_csv, fieldnames=[*RUN_ID, *PHASE_HEADER])
        raw.writeheader()
        combined.writeheader()
        for rep in range(1, args.reps + 1):
            for ci, case in enumerate(args.cases):
                order = ARMS if (rep - 1 + ci) % 2 == 0 else ARMS[::-1]
                for position, arm in enumerate(order, 1):
                    identity = {"case": case, "rep": rep, "arm": arm, "position": position}
                    name = f"{case}-{rep}-{arm}"
                    run_root = Path(tempfile.mkdtemp(prefix=name + "-", dir=work))
                    dataset = run_root / "dataset"
                    phase_file = phases / f"{name}.csv"
                    stats = process(binaries[arm], dataset, case, phase_file)
                    raw.writerow({**identity, **stats})
                    processes.flush()
                    if stats["exit"] != 0:
                        raise SystemExit(f"{name} exited {stats['exit']}; retained {run_root} and {phase_file.with_suffix('.log')}")
                    totals = phase_totals(phase_file, combined, identity)
                    phases_csv.flush()
                    totals["whole_process"] = {k: stats[k] for k in RUN_METRICS if k in stats}
                    results[(case, rep, arm)] = totals
                    shutil.rmtree(run_root)
    paired_summary(results, args.cases, args.reps, output / "paired.csv")


if __name__ == "__main__":
    main()
