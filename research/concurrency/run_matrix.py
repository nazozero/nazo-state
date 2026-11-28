#!/usr/bin/env python3
"""Run the predeclared mechanism matrix, retaining one small aggregate row/run."""
import argparse
import csv
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import random
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
BACKENDS = ("packed-sc", "split-sc", "rwlock", "pair-rwlock", "pair-mutex", "store")
SCENARIOS = (
    "point-hot-read", "pair-hot-read", "pair-uniform-read", "pair-hot-95r",
    "pair-hot-50r", "pair-hot-write", "pair-disjoint-95r", "pair-disjoint-write",
)


def execute(command, timeout):
    # wait4 gives per-child CPU and RSS rather than a cumulative child high-water mark.
    child = subprocess.Popen(command, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    started = time.monotonic()
    while True:
        pid, status, usage = os.wait4(child.pid, os.WNOHANG)
        if pid:
            child.returncode = os.waitstatus_to_exitcode(status)
            break
        if time.monotonic() - started > timeout:
            child.kill()
            _, status, usage = os.wait4(child.pid, 0)
            child.returncode = os.waitstatus_to_exitcode(status)
            raise RuntimeError(f"timed out: {command}")
        time.sleep(0.01)
    output, error = child.communicate()
    if child.returncode:
        raise RuntimeError(f"failed {command}\n{error}\n{output}")
    row = next(csv.DictReader(io.StringIO(output)))
    row.update(process_user_s=usage.ru_utime, process_system_s=usage.ru_stime,
               process_peak_rss_kib=usage.ru_maxrss,
               process_wall_s=time.monotonic() - started)
    return row


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--milliseconds", type=int, default=750)
    parser.add_argument("--repetitions", type=int, default=3)
    parser.add_argument("--threads", nargs="+", type=int, default=[1, 4, 8])
    parser.add_argument("--scenarios", nargs="+", choices=SCENARIOS, default=list(SCENARIOS))
    parser.add_argument("--backends", nargs="+", choices=BACKENDS, default=["packed-sc", "rwlock", "store"])
    parser.add_argument("--seed", type=int, default=9001)
    args = parser.parse_args()
    if args.output.exists():
        raise SystemExit("choose a new output directory; existing evidence is not overwritten")
    binary = HERE / "kernel/target/release/measure"
    if not binary.is_file():
        raise SystemExit("build the release measure binary first (kernel/README.md)")
    args.output.mkdir(parents=True)
    affinity = sorted(os.sched_getaffinity(0))[:8]
    os.sched_setaffinity(0, affinity)
    cpuinfo = Path("/proc/cpuinfo").read_text()
    cpu_model = next(line.split(":", 1)[1].strip() for line in cpuinfo.splitlines()
                     if line.startswith("model name"))
    sources = [HERE / "kernel/src/lib.rs", HERE / "kernel/src/split.rs", HERE / "kernel/src/bin/measure.rs", HERE / "run_matrix.py"]
    metadata = {
        "date_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "baseline_commit": "306d40af3cbf2fa591ddc7735064078ce2000903",
        "research_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
        "source_sha256": {str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest() for p in sources},
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "rustc": subprocess.check_output(["rustc", "+1.100.0", "-Vv"], text=True),
        "kernel": platform.uname()._asdict(), "cpu_model": cpu_model,
        "process_cpu_affinity": affinity, "individual_worker_pinning": False,
        "guest_cpu_count": os.cpu_count(),
        "guest_memtotal": Path("/proc/meminfo").read_text().splitlines()[0],
        "cpu_max_available": Path("/sys/fs/cgroup/cpu.max").exists(),
        "hardware_counters": "not collected; source/assembly counts are not measured coherence traffic",
        "milliseconds": args.milliseconds, "warmup_ms": 200, "repetitions": args.repetitions,
        "threads": args.threads, "scenarios": args.scenarios, "backends": args.backends,
        "base_seed": args.seed, "ordering_seed": 61129,
        "latency": "sampled closed-loop operation + clock overhead; not open-loop service latency",
        "resources": "wait4 CPU/RSS include startup, warmup, timed phase, validation and sample sorting",
        "raw_per_operation_samples_retained": False,
    }
    (args.output / "environment.json").write_text(json.dumps(metadata, indent=2) + "\n")
    runs = [(rep, backend, scene, threads)
            for rep in range(args.repetitions)
            for backend in args.backends for scene in args.scenarios for threads in args.threads]
    random.Random(61129).shuffle(runs)
    with (args.output / "runs.csv").open("w", newline="") as target:
        writer = None
        for index, (rep, backend, scene, threads) in enumerate(runs):
            command = [str(binary), backend, scene, str(threads), str(args.milliseconds), str(args.seed + rep * 104729)]
            row = execute(command, max(30, args.milliseconds / 1000 + 10))
            row = {"run_order": index, "repetition": rep, **row}
            if writer is None:
                writer = csv.DictWriter(target, fieldnames=row)
                writer.writeheader()
            writer.writerow(row)
            target.flush()
            if (index + 1) % 12 == 0 or index + 1 == len(runs):
                print(f"completed {index + 1}/{len(runs)}", flush=True)


if __name__ == "__main__":
    main()
