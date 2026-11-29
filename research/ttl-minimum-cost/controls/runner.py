#!/usr/bin/env python3
"""Run a finite, source-bound TTL-index campaign; retain failures without retries."""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import csv
import fcntl
import gzip
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import random
import statistics
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
LOCK = Path("/tmp/nazo-state-round5-timing.lock")
ENGINES = ("direct", "heap", "wheel")
WORKLOADS = ("no-ttl", "sparse", "burst", "renew-min", "renew-far", "cancel")
KINDS = ("read", "renew", "put", "sweep")
KEYS = ("engine", "workload", "keys", "requested_ops", "phase")


def sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def utc() -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


def write_json(path: Path, value) -> None:
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n")


def command(*args: str) -> str:
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def source_map() -> dict[str, str]:
    files = [HERE / "Cargo.toml", HERE / "Cargo.lock", HERE / "runner.py", ROOT / "rust-toolchain.toml"]
    files += sorted((HERE / "src").rglob("*.rs"))
    files += [HERE / "src/time/wheel/SOURCE.json", HERE / "src/time/wheel/LICENSE"]
    return {str(path.relative_to(ROOT)): sha(path) for path in files}


def verify_vendor() -> dict:
    folder = HERE / "src/time/wheel"
    provenance = json.loads((folder / "SOURCE.json").read_text())
    for item in provenance["files"]:
        path = folder / item["name"]
        assert path.stat().st_size == item["bytes"], item["name"]
        assert sha(path) == item["sha256"], item["name"]
    return provenance


def plan(args) -> list[dict]:
    configurations = []
    for work in WORKLOADS:
        for engine in ENGINES:
            for phase in ("throughput", "latency"):
                configurations.append(dict(engine=engine, workload=work, keys=args.keys,
                                           requested_ops=args.ops, phase=phase))
    if not args.skip_large:
        for work in ("sparse", "renew-min", "burst"):
            for engine in ENGINES:
                configurations.append(dict(engine=engine, workload=work, keys=args.large_keys,
                                           requested_ops=args.large_ops, phase="throughput"))
    rng = random.Random(args.order_seed)
    tasks = []
    for repeat in range(args.repeats):
        batch = [dict(c, repeat=repeat) for c in configurations]
        rng.shuffle(batch)
        tasks.extend(batch)
    for ordinal, task in enumerate(tasks):
        task["ordinal"] = ordinal
    return tasks


def verify_distribution(stats, histogram, expected_n: int) -> None:
    assert all(isinstance(ns, int) and ns >= 0 and isinstance(count, int) and count > 0
               for ns, count in histogram), "invalid histogram bin"
    assert all(histogram[i][0] < histogram[i + 1][0] for i in range(len(histogram) - 1)), "unordered bins"
    n = sum(count for _, count in histogram)
    assert n == expected_n, (n, expected_n)
    if n == 0:
        assert stats is None
        return
    assert stats["samples"] == n
    for name, numerator, denominator in (("p50_ns", 1, 2), ("p95_ns", 95, 100),
                                         ("p99_ns", 99, 100), ("p999_ns", 999, 1000)):
        if name == "p999_ns" and n < 100_000:
            assert stats[name] is None, "insufficient P99.9 samples"
            continue
        rank = (n * numerator + denominator - 1) // denominator
        cumulative = 0
        actual = None
        for ns, count in histogram:
            cumulative += count
            if cumulative >= rank:
                actual = ns
                break
        assert stats[name] == actual, (name, stats[name], actual)
    assert stats["max_ns"] == histogram[-1][0]


def validate(task: dict, observation: dict) -> None:
    for name, field in (("engine", "engine"), ("workload", "work"), ("keys", "keys"),
                        ("requested_ops", "requested_operations"), ("phase", "phase")):
        assert observation[field] == task[name], (name, observation[field], task[name])
    count = observation["operations"]
    assert count >= task["requested_ops"]
    assert sum(observation["operation_counts"].values()) == count
    assert observation["elapsed_ns"] > 0 and observation["process_cpu_ns"] > 0
    for metric, expected in (("ns_per_operation", observation["elapsed_ns"] / count),
                             ("operations_per_second", count * 1e9 / observation["elapsed_ns"]),
                             ("cpu_ns_per_operation", observation["process_cpu_ns"] / count)):
        assert math.isclose(observation[metric], expected, rel_tol=1e-12, abs_tol=1e-8), metric
    assert observation["oracle"].startswith("passed:"), "child oracle did not report success"
    expected_residents = task["keys"] if task["workload"] in ("no-ttl", "sparse", "burst") else 0
    assert observation["final_residents"] == expected_residents
    assert observation["final_index"]["auxiliary_active"] == 0, "drain left TTL obligations"
    if task["phase"] == "latency":
        merged = Counter()
        for kind in KINDS:
            histogram = observation["histograms_ns"][kind]
            verify_distribution(observation["latency_by_kind"][kind], histogram,
                                observation["operation_counts"][kind])
            merged.update(dict(histogram))
        verify_distribution(observation["latency"], sorted(merged.items()), count)
    else:
        assert observation["latency"] is None
        assert all(observation["latency_by_kind"][kind] is None for kind in KINDS)
        assert all(not observation["histograms_ns"][kind] for kind in KINDS)


def nested(value, *path):
    for name in path:
        if not isinstance(value, dict):
            return None
        value = value.get(name)
    return value


def summarize(rows: list[dict], output: Path) -> None:
    groups = defaultdict(list)
    metrics = {name: (name,) for name in ("operations", "elapsed_ns", "process_cpu_ns", "ns_per_operation",
                                         "operations_per_second", "cpu_ns_per_operation", "setup_ns", "drop_ns",
                                         "final_residents", "final_map_capacity")}
    for name in ("p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns", "samples"):
        metrics[name] = ("latency", name)
        for kind in KINDS:
            metrics[f"{kind}_{name}"] = ("latency_by_kind", kind, name)
    for stage in ("baseline", "populated", "completed", "post_drop"):
        for field in ("rss_kib", "pss_kib", "lifetime_rss_peak_kib"):
            metrics[f"{stage}_{field}"] = ("memory", stage, field)
    for stage in ("initial_index", "final_index"):
        for field in ("auxiliary_active", "auxiliary_capacity", "node_capacity", "free_capacity",
                      "heap_capacity", "node_bytes", "record_bytes", "index_struct_bytes", "stale_timers"):
            metrics[f"{stage}_{field}"] = (stage, field)
    for field in ("removed", "examined"):
        metrics[f"reclaim_{field}"] = ("reclaim", field)
    for kind in KINDS:
        metrics[f"count_{kind}"] = ("operation_counts", kind)
    for row in rows:
        groups[tuple(row["task"][k] for k in KEYS)].append(row["observation"])
    with output.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(KEYS) + ["metric", "n", "min", "median", "max"])
        writer.writeheader()
        for group, observations in sorted(groups.items()):
            for name, path in metrics.items():
                samples = [v for row in observations if (v := nested(row, *path)) is not None]
                if samples:
                    writer.writerow(dict(zip(KEYS, group), metric=name, n=len(samples), min=min(samples),
                                         median=statistics.median(samples), max=max(samples)))


def archive(raw: Path) -> dict:
    if not raw.exists():
        return {}
    content = raw.read_bytes()
    destination = raw.with_suffix(raw.suffix + ".gz")
    with destination.open("wb") as out:
        with gzip.GzipFile(filename="", mode="wb", fileobj=out, mtime=0) as compressed:
            compressed.write(content)
    assert gzip.decompress(destination.read_bytes()) == content
    raw.unlink()
    return {"runs_sha256": hashlib.sha256(content).hexdigest(),
            "runs_gzip_sha256": sha(destination), "runs_raw_bytes": len(content),
            "runs_gzip_bytes": destination.stat().st_size}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--keys", type=int, default=4096)
    parser.add_argument("--ops", type=int, default=400_000)
    parser.add_argument("--large-keys", type=int, default=65536)
    parser.add_argument("--large-ops", type=int, default=100_000)
    parser.add_argument("--skip-large", action="store_true")
    parser.add_argument("--order-seed", type=int, default=0x50_11_30)
    parser.add_argument("--cpus", default="0")
    parser.add_argument("--timeout-seconds", type=int, default=300)
    parser.add_argument("--cargo-home", default="/home/agent/.cargo")
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--plan-only", action="store_true")
    args = parser.parse_args()
    if min(args.repeats, args.keys, args.ops, args.large_keys, args.large_ops, args.timeout_seconds) <= 0:
        parser.error("counts and timeout must be positive")
    if not args.smoke and args.ops < 100_000:
        parser.error("formal aggregate tail pass requires >=100000 samples; use --smoke for diagnostics")
    tasks = plan(args)
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    manifest = {"schema": 1, "created_utc": utc(), "expected_rows": len(tasks), "tasks": tasks,
                "label": "smoke" if args.smoke else "exploratory shared-guest component measurements",
                "parameters": {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()},
                "lock": str(LOCK), "vendor": verify_vendor(),
                "limits": ["Single-thread exact logical-time index components, not full concurrent or durable engines",
                           "Integer nanosecond wheel horizon <2^36; no rounding and no runtime clock reads",
                           "Shared guest; no physical CPU exclusivity, topology, PMU or fixed-arrival SLO claim",
                           "Throughput and closed-loop latency are separate processes",
                           "All complete cycles, final drain, maintenance and native destruction are charged",
                           "P99.9 requires >=100000 observations in that distribution, including individual operation kinds",
                           "RSS/PSS include common trace, oracle and harness; type sizes are not allocator measurements",
                           "Failures and adverse runs are preserved; no retry or replacement"]}
    if args.plan_only:
        manifest.update(plan_only=True, source_sha256=source_map())
        write_json(args.output / "manifest.json", manifest)
        print(json.dumps({"planned_rows": len(tasks), "manifest": str(args.output / "manifest.json")}))
        return
    manifest["build_pending"] = True
    write_json(args.output / "manifest.json", manifest)
    rows = []
    status = "failed"
    build_env = os.environ.copy()
    build_env["CARGO_HOME"] = args.cargo_home
    build_env["CARGO_TARGET_DIR"] = str(HERE / "target")
    binary = HERE / "target/release/nazo-ttl-controls"
    source = {}
    build_argv = ["/home/agent/.cargo/bin/cargo", "+1.100.0", "build", "--release", "--locked", "--offline",
                  "--manifest-path", str(HERE / "Cargo.toml")]
    with LOCK.open("a") as lock:
        print(f"waiting for shared measurement lock: {LOCK}", flush=True)
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            source = source_map()
            build = subprocess.run(build_argv, cwd=ROOT, env=build_env, capture_output=True, text=True)
            (args.output / "build.log").write_text(build.stdout + build.stderr)
            assert build.returncode == 0, "build failed; exact log retained"
            assert source_map() == source, "source changed during build"
            build_receipt = {"argv": build_argv, "cargo_home": args.cargo_home,
                             "source_before": source, "source_after": source_map(),
                             "build_environment": {k: build_env.get(k) for k in ("CARGO_TARGET_DIR", "RUSTFLAGS",
                                                       "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "CARGO_BUILD_TARGET")},
                             "binary_sha256": sha(binary), "build_log_sha256": sha(args.output / "build.log")}
            write_json(args.output / "build-receipt.json", build_receipt)
            manifest.update(build_pending=False, started_utc=utc(), git_head=command("git", "rev-parse", "HEAD"), source_sha256=source,
                            build_receipt_sha256=sha(args.output / "build-receipt.json"), binary=str(binary),
                            binary_sha256=sha(binary), rustc=command("/home/agent/.cargo/bin/rustc", "+1.100.0", "-Vv"),
                            uname=platform.uname()._asdict(), cpuinfo=Path("/proc/cpuinfo").read_text(),
                            parent_affinity=sorted(os.sched_getaffinity(0)))
            write_json(args.output / "manifest.json", manifest)
            print(f"built fixed source/ELF; starting {len(tasks)} serial tasks", flush=True)
            with (args.output / "runs.jsonl").open("x") as stream:
                for task in tasks:
                    assert source_map() == source, "source changed after freeze; partial campaign retained"
                    assert sha(binary) == manifest["binary_sha256"], "measured ELF changed"
                    argv = ["taskset", "-c", args.cpus, str(binary), task["engine"], task["workload"],
                            str(task["keys"]), str(task["requested_ops"]), task["phase"]]
                    failure = {"task": task, "argv": argv, "started_utc": utc()}
                    try:
                        completed = subprocess.run(argv, cwd=ROOT, capture_output=True, text=True,
                                                   timeout=args.timeout_seconds)
                        failure.update(returncode=completed.returncode, stdout=completed.stdout, stderr=completed.stderr)
                        if completed.returncode:
                            raise RuntimeError(f"task {task['ordinal']} failed; no automatic retry")
                        observation = json.loads(completed.stdout)
                        validate(task, observation)
                    except subprocess.TimeoutExpired as error:
                        failure.update(validation_error=repr(error), stdout=(error.stdout or b"").decode(errors="replace"),
                                       stderr=(error.stderr or b"").decode(errors="replace"))
                        write_json(args.output / "failure.json", failure)
                        raise
                    except Exception as error:
                        failure["validation_error"] = repr(error)
                        write_json(args.output / "failure.json", failure)
                        raise
                    row = {"task": task, "argv": argv, "observation": observation, "stderr": completed.stderr,
                           "stdout_sha256": hashlib.sha256(completed.stdout.encode()).hexdigest(),
                           "started_utc": failure["started_utc"], "completed_utc": utc()}
                    stream.write(json.dumps(row, separators=(",", ":")) + "\n")
                    stream.flush()
                    rows.append(row)
                    if len(rows) % 5 == 0 or len(rows) == len(tasks):
                        print(f"completed {len(rows)}/{len(tasks)}", flush=True)
            assert source_map() == source
            assert sha(binary) == manifest["binary_sha256"]
            status = "complete"
        except Exception as error:
            if not (args.output / "failure.json").exists():
                write_json(args.output / "failure.json", {"error": repr(error), "completed_rows": len(rows), "utc": utc()})
            raise
        finally:
            summarize(rows, args.output / "summary.csv")
            receipt = {"status": status, "completed_rows": len(rows), "expected_rows": len(tasks),
                       "completed_utc": utc(), "source_unchanged": bool(source) and source_map() == source,
                       "binary_sha256": manifest.get("binary_sha256"),
                       "all_completed_exact_state_checks": "passed in each child",
                       "histograms_recomputed": True, "summary_sha256": sha(args.output / "summary.csv"),
                       **archive(args.output / "runs.jsonl")}
            if (args.output / "failure.json").exists():
                receipt["failure_sha256"] = sha(args.output / "failure.json")
            write_json(args.output / "receipt.json", receipt)
    print(json.dumps({"status": status, "completed_rows": len(rows), "output": str(args.output)}), flush=True)


if __name__ == "__main__":
    main()
