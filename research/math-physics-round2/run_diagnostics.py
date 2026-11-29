#!/usr/bin/env python3
"""Reproducible shared-host diagnostics; this runner never certifies isolation.

One child process at a time, deterministic shuffled cases, fixed total foreground
operations across thread counts. Raw operation samples, resource usage and all
commands are retained. Timings include only the explicitly labelled phases;
whole-process CPU/RSS include population, validation, output and excluded reset.
"""
import argparse
import csv
import gzip
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parent.parent


def sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def percentile(values, fraction):
    if not values:
        return None
    values = sorted(values)
    return values[max(0, math.ceil(fraction * len(values)) - 1)]


def one(command, cpus):
    with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as error:
        started = time.monotonic()
        process = subprocess.Popen(command, stdout=output, stderr=error,
                                   preexec_fn=lambda: os.sched_setaffinity(0, cpus))
        while True:
            pid, status, usage = os.wait4(process.pid, os.WNOHANG)
            if pid:
                process.returncode = os.waitstatus_to_exitcode(status)
                break
            if time.monotonic() - started > 120:
                process.kill()
                _, status, usage = os.wait4(process.pid, 0)
                process.returncode = os.waitstatus_to_exitcode(status)
                raise RuntimeError(f"diagnostic child timeout: {command}")
            time.sleep(0.01)
        output.seek(0)
        error.seek(0)
        stdout, stderr = output.read().decode(), error.read().decode()
        if process.returncode != 0:
            raise RuntimeError(f"child failed {process.returncode}: {command}\n{stderr}\n{stdout}")
        row = json.loads(stdout)
        row.update(command=command, affinity=cpus,
                   process_user_seconds=usage.ru_utime,
                   process_system_seconds=usage.ru_stime,
                   process_maxrss_kib=usage.ru_maxrss,
                   process_voluntary_context_switches=usage.ru_nvcsw,
                   process_involuntary_context_switches=usage.ru_nivcsw,
                   process_wall_seconds=time.monotonic()-started)
        return row


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--out", required=True)
    p.add_argument("--trials", type=int, default=3)
    p.add_argument("--variants", default="scan,flat,tree,heap,inbox")
    p.add_argument("--suite", choices=["initial", "strengthened", "smoke"], default="initial")
    p.add_argument("--total-ops", type=int, default=262144)
    p.add_argument("--binary", default=str(ROOT/"prototype/target/release/measure"))
    args = p.parse_args()
    out = ROOT/args.out
    out.mkdir(parents=True, exist_ok=False)
    variants = args.variants.split(",")
    binary = str(Path(args.binary).resolve())
    allowed = sorted(os.sched_getaffinity(0))
    workers_list = [w for w in (1, 4, 8) if w <= len(allowed)]
    foregrounds = ["read_partitioned", "extend_partitioned", "shorten_partitioned"]
    sizes = [4096, 65536]
    if args.suite == "strengthened":
        # Revisit the concrete remaining risks: dense rebuilding, quiet/sparse
        # regressions and shared-hot-key contention. Do not duplicate the full
        # original matrix merely to produce more samples.
        foregrounds = ["shorten_partitioned", "read_hot", "reset_hot"]
        sizes = [65536]
    cases = []
    for trial in range(args.trials):
        for workers in workers_list:
            assert args.total_ops % workers == 0
            for workload in foregrounds:
                for variant in variants:
                    cases.append((variant, workload, 16384, workers,
                                  args.total_ops//workers, 9041+trial, trial))
        for n in sizes:
            for workload in ("quiet", "sparse", "dense", "stale", "dirty"):
                for variant in variants:
                    cases.append((variant, workload, n, 1, 5, 9041+trial, trial))
    if args.suite == "smoke":
        cases = [(v, w, 17, 1, 2, 9041, 0) for v in variants
                 for w in ("quiet", "sparse", "dense", "stale", "dirty", "shorten_partitioned")]
    random.Random(0x20261129).shuffle(cases)
    sources = sorted((ROOT/"prototype").rglob("*.rs"))
    sources = [s for s in sources if "target" not in s.parts]
    sources += [ROOT/"run_diagnostics.py", ROOT/"prototype/Cargo.toml",
                ROOT/"prototype/Cargo.lock", ROOT/"prototype/rust-toolchain.toml"]
    manifest = {
        "classification": "shared_host_diagnostic_only",
        "formal_isolation_requirement_met": False,
        "reason": "CPU affinity is not exclusive physical resource ownership",
        "source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=REPO, text=True).strip(),
        "git_status": subprocess.check_output(["git", "status", "--short"], cwd=REPO, text=True),
        "source_sha256": {str(s.relative_to(REPO)): sha(s) for s in sources},
        "binary": binary, "binary_sha256": sha(binary),
        "rustc": subprocess.check_output(["rustc", "-vV"], text=True),
        "cargo": subprocess.check_output(["cargo", "-V"], text=True),
        "host": platform.platform(), "allowed_cpus": allowed,
        "cases": len(cases), "trials": args.trials, "suite": args.suite,
        "case_shuffle_seed": 0x20261129,
        "fixed_foreground_total_operations": args.total_ops,
        "sampling": "Every 128th foreground operation in each worker; raw nanosecond observations retained",
        "latency_quantiles": "nearest rank within a run; sampled descriptive values, no confidence/steady-state claim",
        "resource_scope": "wait4 whole child, including construction/population, validation, reset and output; not hot-path CPU cost",
        "memory_scope": "layout_bytes is known inline/array layout; maxrss is whole process peak; neither is PSS or allocator attribution",
        "concurrency_scope": "partitioned workloads have disjoint per-thread slots; hot resets are globally mixed shortening/extension; cleaner runs afterward",
        "lifecycle_scope": "foreground plus notification sweep and terminal expiry of all slots; no durability or arbitrary-key operations",
        "started_unix": time.time(), "completed": False,
    }
    if "rustc 1.100.0 " not in manifest["rustc"]:
        raise RuntimeError("exact Rust 1.100.0 required")
    (out/"manifest.json").write_text(json.dumps(manifest, indent=2)+"\n")
    summaries = []
    checksums = {}
    last_update = time.monotonic()
    # gzip mtime zero gives a stable container; original sample values are kept.
    with (out/"raw.jsonl.gz").open("wb") as raw_file:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw_file, mtime=0) as raw:
            for ordinal, case in enumerate(cases, 1):
                variant, workload, n, workers, ops, seed, trial = case
                cpus = allowed[:workers]
                command = [binary, variant, workload, str(n), str(workers), str(ops), str(seed)]
                row = one(command, cpus)
                row.update(ordinal=ordinal, trial=trial)
                key = (workload, n, workers, ops, seed)
                signature = (row["checksum"], row["successful"], row["removed"])
                if key in checksums and checksums[key] != signature:
                    raise RuntimeError(f"cross-control result mismatch: {key}: {signature} != {checksums[key]}")
                checksums[key] = signature
                raw.write((json.dumps(row, separators=(",", ":"))+"\n").encode())
                raw.flush()
                latencies = row.pop("latency_ns")
                maintenance_latencies = row.pop("maintenance_latency_ns")
                row.pop("command"); row.pop("affinity")
                row["latency_samples"] = len(latencies)
                for q in (0.5, 0.99, 0.999):
                    row[f"sample_p{q*100:g}_ns"] = percentile(latencies, q)
                row["sample_max_ns"] = max(latencies, default=0)
                row["maintenance_sample_max_ns"] = max(maintenance_latencies, default=0)
                row["lifecycle_ns"] = row["foreground_ns"]+row["maintenance_ns"]
                summaries.append(row)
                if time.monotonic()-last_update > 10 or ordinal == len(cases):
                    print(f"{ordinal}/{len(cases)} complete; {variant} {workload} n={n} workers={workers}", flush=True)
                    last_update = time.monotonic()
    with (out/"trials.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(summaries[0]))
        writer.writeheader(); writer.writerows(summaries)
    manifest.update(completed=True, finished_unix=time.time(),
                    raw_sha256=sha(out/"raw.jsonl.gz"), trials_sha256=sha(out/"trials.csv"))
    (out/"manifest.json").write_text(json.dumps(manifest, indent=2)+"\n")
    print(f"saved {len(cases)} verified diagnostic trials to {out}", flush=True)


if __name__ == "__main__":
    main()
