#!/usr/bin/env python3
"""Run serially on one available CPU; retain small normalized aggregate evidence."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import platform
import resource
import subprocess
import time

ROOT = Path(__file__).resolve().parents[1]
TIMING = ["scenario", "kind", "n", "rep", "order", "elapsed_ns", "setup_ns", "set_ns",
          "cleanup_ns", "max_cleanup_ns", "drain_ns", "lifecycle_ns"]
IDENTITY = ["scenario", "kind", "n"]
SCENARIOS = ("sparse", "dense_renew", "hot_renew", "mass_expiry", "mixed",
             "stale_clustered", "stale_scattered", "long_pause",
             "sparse_occupancy", "poisoned_epoch", "cold_anchor")
KINDS = 11


def read_optional(path):
    try:
        return Path(path).read_text()
    except OSError as error:
        return str(error)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cpu", type=int, default=None)
    parser.add_argument("--sizes", default="1024,65536,1048576")
    parser.add_argument("--reps", type=int, default=11)
    parser.add_argument("--scenarios", default="all",
                        help="all or comma-separated scenario names")
    parser.add_argument("--sweeps", type=int, default=64)
    parser.add_argument("--seed", type=int, default=7953778656936710516)
    args = parser.parse_args()
    scenarios = args.scenarios.split(",")
    if scenarios != ["all"] and (len(set(scenarios)) != len(scenarios)
                                  or any(s not in SCENARIOS for s in scenarios)):
        raise SystemExit(f"Unknown or repeated scenario; choose from {SCENARIOS}")
    allowed = sorted(os.sched_getaffinity(0))
    cpu = args.cpu if args.cpu is not None else allowed[min(2, len(allowed) - 1)]
    if cpu not in allowed:
        raise SystemExit(f"CPU {cpu} not in allowed set {allowed}")
    args.output.mkdir(parents=True, exist_ok=False)
    binary = ROOT / "target/release/bench"
    if not binary.is_file():
        raise SystemExit("Build release bench with Rust 1.100.0 before running")
    env = {
        "uname": platform.uname()._asdict(),
        "initial_affinity": allowed,
        "benchmark_affinity": [cpu],
        "cpuinfo_first_processor": read_optional("/proc/cpuinfo").split("\n\n")[0],
        "meminfo": read_optional("/proc/meminfo"),
        "cpu_quota": read_optional("/sys/fs/cgroup/cpu.max"),
        "cpu_stat": read_optional("/sys/fs/cgroup/cpu.stat"),
        "rustc": subprocess.check_output(["rustc", "-Vv"], text=True),
        "source_sha": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "working_tree_status": subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT, text=True),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "source_hashes": {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest()
                          for p in sorted((ROOT / "src").rglob("*.rs"))},
        "rustflags": os.environ.get("RUSTFLAGS", ""),
        "commands": [],
        "runs": [],
        "method": "Serial single-affinity-CPU component runs; visible VM hardware only; no physical exclusivity claimed.",
    }
    (args.output / "environment.json").write_text(json.dumps(env, indent=2) + "\n")
    os.sched_setaffinity(0, {cpu})
    timing_rows, static_rows = [], []
    for n, scenario in ((n, s) for n in map(int, args.sizes.split(",")) for s in scenarios):
        ops = max(1_048_576, n * 4)
        command = [str(binary), "--n", str(n), "--reps", str(args.reps), "--ops", str(ops),
                   "--sweeps", str(args.sweeps), "--seed", str(args.seed),
                   "--scenario", scenario]
        env["commands"].append(command)
        print(f"Running n={n}, scenario={scenario}, ops={ops}, reps={args.reps}, cpu={cpu}", flush=True)
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        start = time.monotonic()
        completed = subprocess.run(command, cwd=ROOT, text=True, stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE, check=False)
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        label = str(n) if scenario == "all" else f"{n}-{scenario}"
        (args.output / f"validation-{label}.txt").write_text(completed.stderr)
        if completed.returncode:
            (args.output / f"failed-{label}.csv").write_text(completed.stdout)
            raise SystemExit(f"benchmark n={n} failed ({completed.returncode}): {completed.stderr[-2000:]}")
        rows = list(csv.DictReader(completed.stdout.splitlines()))
        static = {}
        for row in rows:
            timing_rows.append({key: row[key] for key in TIMING})
            key = tuple(row[field] for field in IDENTITY)
            data = {k: v for k, v in row.items() if k not in TIMING or k in IDENTITY}
            if key in static and static[key] != data:
                raise AssertionError(f"non-deterministic work/trace evidence for {key}")
            static[key] = data
        static_rows.extend(static.values())
        expected_rows = (len(SCENARIOS) if scenario == "all" else 1) * KINDS * args.reps
        if len(rows) != expected_rows:
            raise AssertionError(f"expected {expected_rows} rows, received {len(rows)}")
        env["runs"].append({"n": n, "scenario": scenario, "seconds": time.monotonic() - start,
                            "child_user_seconds": after.ru_utime - before.ru_utime,
                            "child_system_seconds": after.ru_stime - before.ru_stime,
                            "cumulative_child_peak_rss_kib": after.ru_maxrss,
                            "rows": len(rows), "exit_status": completed.returncode})
        for name, records in [("timings.csv", timing_rows), ("work.csv", static_rows)]:
            with (args.output / name).open("w", newline="") as stream:
                writer = csv.DictWriter(stream, fieldnames=list(records[0]))
                writer.writeheader()
                writer.writerows(records)
        (args.output / "environment.json").write_text(json.dumps(env, indent=2) + "\n")
        print(f"Completed n={n}, {scenario}: {len(rows)} timed aggregates; exact-set checks passed", flush=True)


if __name__ == "__main__":
    main()
