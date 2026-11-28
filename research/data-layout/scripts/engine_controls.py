#!/usr/bin/env python3
"""Fixed-baseline engine context; never compare these rates with dictionary rows.

The unchanged repository harness supplies native borrowed byte reads, live TTL
reads, overwrites, integer increments, NX and successful-path isolated pairs.
Valkey is a real owned loopback server with pipeline=1. All processes share the
same eight-CPU affinity budget. This is a short reference screen, not a new
engine implementation or a durability evaluation.
"""

import argparse
import csv
import datetime
import hashlib
import json
import os
from pathlib import Path
import random
import signal
import subprocess


ROOT = Path(__file__).resolve().parents[3]
BASELINE = "306d40af3cbf2fa591ddc7735064078ce2000903"
FIELDS = ["order", "repeat", "engine", "workload", "threads", "shards", "keys", "payload", "seconds",
          "attempted", "successful", "errors", "ops_per_second", "latency_kind", "samples", "p50_ns", "p95_ns", "p99_ns",
          "p999_ns", "max_sampled_ns", "total_cpu_cores", "sampled_total_peak_rss_kib", "sampled_total_peak_pss_kib",
          "claimed", "rejected", "checksum", "integer_sum_before", "integer_sum_after", "invariant_ok", "rustc",
          "kevy_version", "valkey_version"]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def owned_trial(command, timeout):
    # The process group is created by this trial only, including its Valkey.
    process = subprocess.Popen(command, cwd=ROOT, text=True, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, start_new_session=True)
    try:
        stdout, stderr = process.communicate(timeout=timeout)
        if process.returncode:
            raise RuntimeError(f"trial exit {process.returncode}: {stderr[-8000:]}")
        return stdout
    except BaseException:
        try:
            os.killpg(process.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        try:
            process.communicate(timeout=2)
        except subprocess.TimeoutExpired:
            pass
        # Group members can outlive the parent; kill the owned group even when
        # the parent has already exited after TERM.
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        process.wait()
        raise


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--valkey-server", type=Path, required=True)
    p.add_argument("--binary", type=Path, default=ROOT / "benchmarks/target/release/nazo-state-bench")
    p.add_argument("--seconds", type=float, default=1.0)
    p.add_argument("--warmup", type=float, default=0.25)
    p.add_argument("--repetitions", type=int, default=3)
    p.add_argument("--threads", type=int, nargs="+", default=[1, 4])
    p.add_argument("--workloads", nargs="+", default=["read", "ttl_read", "write", "incr", "nx", "txn"])
    p.add_argument("--cpus", default="0-7")
    p.add_argument("--resume", action="store_true")
    args = p.parse_args()
    args.binary = args.binary.resolve()
    args.valkey_server = args.valkey_server.resolve()
    args.output = args.output.resolve()
    assert args.seconds > 0 and args.warmup >= 0 and args.repetitions > 0
    production_paths = ["src", "Cargo.toml", "Cargo.lock", "benchmarks/src", "benchmarks/Cargo.toml", "benchmarks/Cargo.lock", "benchmarks/build.rs"]
    subprocess.run(["git", "diff", "--exit-code", BASELINE, "--", *production_paths], cwd=ROOT, check=True, capture_output=True)
    files = sorted([*ROOT.joinpath("src").rglob("*.rs"), *ROOT.joinpath("benchmarks/src").rglob("*.rs")])
    files += [ROOT / path for path in production_paths if (ROOT / path).is_file()]
    files.append(Path(__file__).resolve())
    source_hashes = {str(path.relative_to(ROOT)): sha(path) for path in files}
    binary_hash, server_hash = sha(args.binary), sha(args.valkey_server)
    parameters = {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items() if k != "resume"}
    jobs = [(r, w, t, e) for r in range(args.repetitions) for w in args.workloads for t in args.threads for e in ["nazo", "kevy", "valkey"]]
    random.Random(20261129).shuffle(jobs)
    manifest_path = args.output.with_suffix(".manifest.json")
    manifest = {
        "fixed_baseline": BASELINE,
        "parameters": parameters,
        "binary_sha256": binary_hash,
        "server_sha256": server_hash,
        "source_sha256": source_hashes,
        "jobs": jobs,
        "created_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
        "compiler": subprocess.check_output(["rustc", "-Vv"], text=True),
        "scope": "unchanged full engines; no candidate integration; memory-only; each workload has its own existing contract",
    }
    assert manifest["compiler"].startswith("rustc 1.100.0 "), "requires Rust 1.100.0"
    completed = set()
    if args.resume:
        old = json.loads(manifest_path.read_text())
        for field in ["parameters", "binary_sha256", "server_sha256", "source_sha256", "compiler"]:
            assert old[field] == manifest[field], f"resume input changed: {field}"
        raw = args.output.read_bytes()
        assert not raw or raw.endswith(b"\n"), "incomplete final CSV line; preserve previous complete rows before resume"
        with args.output.open(newline="") as stream:
            reader = csv.DictReader(stream)
            assert not raw or reader.fieldnames == FIELDS, "CSV schema/header mismatch"
            for row in reader:
                assert None not in row and all(value is not None for value in row.values()), "incomplete CSV row; preserve prior rows and rerun that job"
                order = int(row["order"])
                assert 0 <= order < len(jobs) and order not in completed, "duplicate/out-of-range trial"
                repeat, workload, threads, engine = jobs[order]
                assert (int(row["repeat"]), row["workload"], int(row["threads"]), row["engine"]) == (repeat, workload, threads, engine), "trial/job mismatch"
                assert int(row["errors"]) == 0 and row["invariant_ok"] == "True", "failed trial cannot be resumed as complete"
                assert int(row["attempted"]) == int(row["successful"]) and float(row["seconds"]) > 0
                completed.add(order)
    else:
        assert not args.output.exists(), "choose a new output or --resume"
        args.output.parent.mkdir(parents=True, exist_ok=True)
        manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
    writer = None
    with args.output.open("a" if args.resume else "x", newline="") as destination:
        for order, (repeat, workload, threads, engine) in enumerate(jobs):
            if order in completed:
                continue
            assert sha(args.binary) == binary_hash and sha(args.valkey_server) == server_hash
            assert all(sha(ROOT / path) == checksum for path, checksum in source_hashes.items())
            command = ["taskset", "-c", args.cpus, str(args.binary), "--engine", engine, "--workload", workload,
                       "--threads", str(threads), "--shards", "256", "--keys", "65536", "--payload", "64",
                       "--mode", "memory", "--seconds", str(args.seconds), "--warmup", str(args.warmup),
                       "--repetitions", "1", "--seed", str(20261129 + repeat), "--pipeline", "1", "--io-threads", "1",
                       "--sample-every", "64", "--directory", str(ROOT / "research/data-layout/work/engine-data"),
                       "--valkey-server", str(args.valkey_server)]
            stdout = owned_trial(command, timeout=120)
            assert sha(args.binary) == binary_hash and sha(args.valkey_server) == server_hash
            records = [json.loads(line) for line in stdout.splitlines() if line.strip()]
            assert len(records) == 1
            report = records[0]
            assert report["rustc"].startswith("rustc 1.100.0 "), "benchmark was built with a different compiler"
            m = report["measurement"]
            assert m["errors"] == 0 and m["invariant_ok"], m
            row = {
                "order": order, "repeat": repeat, "engine": engine, "workload": workload, "threads": threads,
                "shards": 256, "keys": 65536, "payload": 64, "seconds": m["elapsed_seconds"],
                "attempted": m["attempted_operations"], "successful": m["successful_operations"], "errors": m["errors"],
                "ops_per_second": m["successful_operations_per_second"], "latency_kind": m["latency_kind"],
                **m["latency"], "total_cpu_cores": m["total_mean_cpu_cores"],
                "sampled_total_peak_rss_kib": m["sampled_total_peak_rss_kib"],
                "sampled_total_peak_pss_kib": m["sampled_total_peak_pss_kib"],
                "claimed": m["claimed"], "rejected": m["rejected"], "checksum": m["checksum"],
                "integer_sum_before": m["integer_sum_before"], "integer_sum_after": m["integer_sum_after"],
                "invariant_ok": m["invariant_ok"], "rustc": report["rustc"],
                "kevy_version": report["kevy_version"], "valkey_version": report["valkey_version"],
            }
            if writer is None:
                writer = csv.DictWriter(destination, fieldnames=FIELDS)
                if destination.tell() == 0:
                    writer.writeheader()
            writer.writerow(row)
            destination.flush()
            os.fsync(destination.fileno())
            if (order + 1) % 9 == 0:
                print(f"engine controls {order + 1}/{len(jobs)}", flush=True)


if __name__ == "__main__":
    main()
