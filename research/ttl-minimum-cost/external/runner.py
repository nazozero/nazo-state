#!/usr/bin/env python3
"""Serial source/ELF-bound public-API TTL campaign; no retries or result replacement."""
from __future__ import annotations
import argparse
from collections import defaultdict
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
F7 = "ac8f72426d1563c524b933df5c50b9980f461033"
KEYS = ("engine", "work", "keys", "payload_bytes", "ops", "phase")


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def utc():
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


def save(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n")


def command(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def sources():
    paths = [ROOT / "Cargo.toml", ROOT / "Cargo.lock", ROOT / "rust-toolchain.toml",
             HERE / "Cargo.toml", HERE / "Cargo.lock", HERE / "runner.py", HERE.parent / "f7_store.rs"]
    paths += sorted((ROOT / "src").rglob("*.rs"))
    paths += sorted((HERE / "src").rglob("*.rs"))
    return {str(p.relative_to(ROOT)): sha(p) for p in paths}


def plan(args):
    configs = [dict(engine=engine, work=work, keys=args.keys, payload_bytes=size,
                    ops=args.latency_ops if phase == "latency" else args.throughput_ops, phase=phase)
               for engine in ("f7", "candidate", "kevy") for size in (64, 4096)
               for work in ("renew", "cancel-rearm", "ttl-query") for phase in ("throughput", "latency")]
    rng = random.Random(args.order_seed)
    tasks = []
    for repeat in range(args.repeats):
        batch = [dict(c, repeat=repeat) for c in configs]
        rng.shuffle(batch)
        tasks.extend(batch)
    for ordinal, task in enumerate(tasks):
        task["ordinal"] = ordinal
    return tasks


def validate(task, o):
    for k in ("engine", "work", "keys", "payload_bytes", "phase"):
        assert o[k] == task[k], k
    n = task["ops"]
    assert o["operations"] == n
    assert o["threads"] == 1 and o["shards"] == 256
    calls = 2 if task["work"] == "cancel-rearm" else 1
    query = task["work"] == "ttl-query"
    assert o["api_calls_per_action"] == calls
    assert o["paid_api_calls"] == o["valid_returns"] == n * calls
    assert o["true_returns"] == (0 if query else n * calls)
    assert o["finite_query_returns"] == o["ttl_query_calls"] == (n if query else 0)
    assert o["warmup_actions"] == 8192 and o["warmup_api_calls"] == 8192 * calls
    assert o["setup_api_calls"] == task["keys"]
    assert o["relative_ttl_calls"] == (0 if query else n)
    assert o["caller_instant_now_calls"] == (0 if task["engine"] == "kevy" else n)
    oracle = o["oracle"]
    assert oracle["result"] == "passed" and oracle["keys_checked"] == task["keys"]
    assert oracle["payload_bytes_checked"] == task["keys"] * task["payload_bytes"]
    assert oracle["expired_events"] == 0
    assert oracle["all_final_deadlines"] == "live and finite"
    assert oracle["all_bool_returns"] == (None if query else "true")
    assert oracle["all_query_returns"] == ("remaining milliseconds in (0, 3600000]" if query else None)
    assert 0 <= oracle["minimum_remaining_ttl_ms"] <= oracle["maximum_remaining_ttl_ms"] <= 3_600_000
    for metric, expected in (("ns_per_operation", o["elapsed_ns"] / n),
                             ("operations_per_second", n * 1e9 / o["elapsed_ns"]),
                             ("cpu_ns_per_operation", o["process_cpu_ns"] / n)):
        assert math.isclose(o[metric], expected, rel_tol=1e-12, abs_tol=1e-8), metric
    if task["phase"] == "throughput":
        assert o["latency"] is None
        return
    stats = o["latency"]
    hist = stats["histogram"]
    assert stats["samples"] == sum(c for _, c in hist) == n
    assert all(isinstance(ns, int) and ns >= 0 and isinstance(c, int) and c > 0 for ns, c in hist)
    assert all(hist[i][0] < hist[i + 1][0] for i in range(len(hist) - 1))
    for name, a, b in (("p50_ns", 1, 2), ("p95_ns", 95, 100), ("p99_ns", 99, 100), ("p999_ns", 999, 1000)):
        if name == "p999_ns" and n < 100_000:
            assert stats[name] is None
            continue
        rank = (n * a + b - 1) // b
        count = 0
        for ns, c in hist:
            count += c
            if count >= rank:
                assert stats[name] == ns, (name, stats[name], ns)
                break
    assert stats["max_ns"] == hist[-1][0]


def nested(value, *path):
    for name in path:
        if not isinstance(value, dict):
            return None
        value = value.get(name)
    return value


def summarize(rows, path):
    groups = defaultdict(list)
    for row in rows:
        groups[tuple(row["task"][k] for k in KEYS)].append(row["observation"])
    metrics = {m: (m,) for m in ("operations_per_second", "ns_per_operation", "cpu_ns_per_operation",
                                  "elapsed_ns", "process_cpu_ns", "setup_ns", "destruction_ns",
                                  "paid_api_calls", "true_returns", "finite_query_returns")}
    for m in ("p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns", "samples"):
        metrics[m] = ("latency", m)
    for stage in ("baseline", "populated", "completed", "post_drop"):
        for m in ("rss_kib", "pss_kib", "lifetime_rss_peak_kib"):
            metrics[f"{stage}_{m}"] = ("memory", stage, m)
    with path.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(KEYS) + ["metric", "n", "min", "median", "max"])
        writer.writeheader()
        for group, observations in sorted(groups.items()):
            for name, path in metrics.items():
                samples = [v for o in observations if (v := nested(o, *path)) is not None]
                if samples:
                    writer.writerow(dict(zip(KEYS, group), metric=name, n=len(samples), min=min(samples),
                                         median=statistics.median(samples), max=max(samples)))


def compress(path):
    if not path.exists():
        return {}
    content = path.read_bytes()
    out = path.with_suffix(path.suffix + ".gz")
    with out.open("wb") as target:
        with gzip.GzipFile(filename="", mode="wb", fileobj=target, mtime=0) as archive:
            archive.write(content)
    assert gzip.decompress(out.read_bytes()) == content
    path.unlink()
    return {"runs_sha256": hashlib.sha256(content).hexdigest(), "runs_gzip_sha256": sha(out),
            "runs_raw_bytes": len(content), "runs_gzip_bytes": out.stat().st_size}


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--keys", type=int, default=8192)
    p.add_argument("--throughput-ops", type=int, default=400_000)
    p.add_argument("--latency-ops", type=int, default=100_000)
    p.add_argument("--repeats", type=int, default=3)
    p.add_argument("--order-seed", type=int, default=0x50_61_30)
    p.add_argument("--cpus", default="0")
    p.add_argument("--timeout-seconds", type=int, default=300)
    p.add_argument("--cargo-home", default="/workspace/scratch/f24e11454917/toolchain/cargo")
    p.add_argument("--plan-only", action="store_true")
    p.add_argument("--smoke", action="store_true")
    args = p.parse_args()
    if min(args.keys, args.throughput_ops, args.latency_ops, args.repeats, args.timeout_seconds) <= 0:
        p.error("counts must be positive")
    if not args.smoke and args.latency_ops < 100_000:
        p.error("formal tail pass requires >=100000 actions; use --smoke for diagnostics")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    tasks = plan(args)
    manifest = {"schema": 1, "created_utc": utc(), "tasks": tasks, "expected_rows": len(tasks),
                "label": "smoke" if args.smoke else "exploratory single-thread public-API TTL measurements",
                "parameters": {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()},
                "f7_commit": F7, "kevy_version": "7.0.0", "lock": str(LOCK), "build_pending": True,
                "limits": ["In-memory public APIs, one-hour live TTLs; no cross-engine durability conclusion",
                           "F7 copies existing native payload through update because it lacks metadata-only mutation",
                           "Candidate and F7 charge Instant::now plus Duration for each relative-TTL request",
                           "ttl-query uses native update/Keep plus a callback Instant::now and Kevy public ttl_ms; full locks and clocks are charged",
                           "Kevy expire retains real public API conversion/frame overhead even without AOF data directory",
                           "cancel-rearm latency is a complete two-call action, never divided by two",
                           "No fixed-arrival SLO, physical exclusivity, PMU or topology certification",
                           "RSS/PSS include process and harness; Kevy empty-table teardown may remain asynchronous",
                           "Every successful row, exact histogram and any failure are retained; no retries"]}
    if args.plan_only:
        manifest.update(plan_only=True, source_sha256=sources())
        save(args.output / "manifest.json", manifest)
        print(json.dumps({"planned_rows": len(tasks), "manifest": str(args.output / "manifest.json")}))
        return
    save(args.output / "manifest.json", manifest)
    rows = []
    status = "failed"
    source = {}
    binary = HERE / "target/release/nazo-ttl-external"
    build_env = os.environ.copy()
    build_env["CARGO_HOME"] = args.cargo_home
    build_env["CARGO_TARGET_DIR"] = str(HERE / "target")
    build_argv = ["/home/agent/.cargo/bin/cargo", "+1.100.0", "build", "--release", "--locked", "--offline",
                  "--manifest-path", str(HERE / "Cargo.toml")]
    with LOCK.open("a") as lock:
        print(f"waiting for shared measurement lock: {LOCK}", flush=True)
        fcntl.flock(lock, fcntl.LOCK_EX)
        try:
            assert subprocess.check_output(["git", "show", f"{F7}:src/store.rs"], cwd=ROOT) == (HERE.parent / "f7_store.rs").read_bytes()
            source = sources()
            build = subprocess.run(build_argv, cwd=ROOT, env=build_env, capture_output=True, text=True)
            (args.output / "build.log").write_text(build.stdout + build.stderr)
            assert build.returncode == 0, "build failed; log retained"
            assert sources() == source, "source changed during build"
            receipt = {"argv": build_argv, "source_before": source, "source_after": sources(),
                       "binary_sha256": sha(binary), "build_log_sha256": sha(args.output / "build.log"),
                       "build_environment": {k: build_env.get(k) for k in ("CARGO_HOME", "CARGO_TARGET_DIR", "RUSTFLAGS",
                                                               "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "CARGO_BUILD_TARGET")}}
            save(args.output / "build-receipt.json", receipt)
            manifest.update(build_pending=False, started_utc=utc(), source_sha256=source,
                            binary_sha256=sha(binary), binary=str(binary), git_head=command("git", "rev-parse", "HEAD"),
                            build_receipt_sha256=sha(args.output / "build-receipt.json"),
                            rustc=command("/home/agent/.cargo/bin/rustc", "+1.100.0", "-Vv"),
                            uname=platform.uname()._asdict(), cpuinfo=Path("/proc/cpuinfo").read_text(),
                            parent_affinity=sorted(os.sched_getaffinity(0)))
            save(args.output / "manifest.json", manifest)
            print(f"built fixed source/ELF; starting {len(tasks)} serial tasks", flush=True)
            with (args.output / "runs.jsonl").open("x") as stream:
                for task in tasks:
                    assert sources() == source, "source changed after freeze; preserve partial results"
                    assert sha(binary) == manifest["binary_sha256"], "measured ELF changed"
                    argv = ["taskset", "-c", args.cpus, str(binary), task["engine"], task["work"], str(task["keys"]),
                            str(task["payload_bytes"]), str(task["ops"]), task["phase"]]
                    failure = {"task": task, "argv": argv, "started_utc": utc()}
                    try:
                        done = subprocess.run(argv, cwd=ROOT, capture_output=True, text=True, timeout=args.timeout_seconds)
                        failure.update(returncode=done.returncode, stdout=done.stdout, stderr=done.stderr)
                        assert done.returncode == 0, "child failed; no retry"
                        observation = json.loads(done.stdout)
                        validate(task, observation)
                    except subprocess.TimeoutExpired as error:
                        failure.update(error=repr(error), stdout=(error.stdout or b"").decode(errors="replace"),
                                       stderr=(error.stderr or b"").decode(errors="replace"))
                        save(args.output / "failure.json", failure)
                        raise
                    except Exception as error:
                        failure["validation_error"] = repr(error)
                        save(args.output / "failure.json", failure)
                        raise
                    row = {"task": task, "argv": argv, "observation": observation, "stderr": done.stderr,
                           "stdout_sha256": hashlib.sha256(done.stdout.encode()).hexdigest(),
                           "started_utc": failure["started_utc"], "completed_utc": utc()}
                    stream.write(json.dumps(row, separators=(",", ":")) + "\n")
                    stream.flush()
                    rows.append(row)
                    if len(rows) % 6 == 0 or len(rows) == len(tasks):
                        print(f"completed {len(rows)}/{len(tasks)}", flush=True)
            assert sources() == source and sha(binary) == manifest["binary_sha256"]
            status = "complete"
        except Exception as error:
            if not (args.output / "failure.json").exists():
                save(args.output / "failure.json", {"error": repr(error), "completed_rows": len(rows), "utc": utc()})
            raise
        finally:
            summarize(rows, args.output / "summary.csv")
            receipt = {"status": status, "completed_rows": len(rows), "expected_rows": len(tasks),
                       "completed_utc": utc(), "source_unchanged": bool(source) and sources() == source,
                       "binary_sha256": manifest.get("binary_sha256"), "summary_sha256": sha(args.output / "summary.csv"),
                       "exact_state_checks": "passed in completed children", "verified_rows": len(rows),
                       "histograms_recomputed": True,
                       **compress(args.output / "runs.jsonl")}
            if (args.output / "failure.json").exists():
                receipt["failure_sha256"] = sha(args.output / "failure.json")
            save(args.output / "receipt.json", receipt)
    print(json.dumps({"status": status, "completed_rows": len(rows), "output": str(args.output)}), flush=True)


if __name__ == "__main__":
    main()
