#!/usr/bin/env python3
"""Finite, serial, source-bound new campaign. Never overwrites a result directory."""
from __future__ import annotations
import argparse
import csv
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import statistics
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
BASE = "306d40af3cbf2fa591ddc7735064078ce2000903"
ENGINES = ["baseline", "f7", "candidate"]
NATIVE = ["read", "miss", "ttl-read", "overwrite", "churn", "tx2", "tx-churn",
          "renew", "sparse-expire", "no-due-sweep", "dense-expire"]
EXPIRY = ["renew", "sparse-expire", "no-due-sweep", "dense-expire"]
BYTES = ["read", "miss", "write", "mixed50", "ttl-read"]


def sha(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def source_map() -> dict[str, str]:
    files = [ROOT / "Cargo.toml", ROOT / "Cargo.lock", HERE / "Cargo.toml", HERE / "Cargo.lock",
             HERE / "rust-toolchain.toml", HERE / "runner.py", HERE.parent.parent / "42-baseline-round7/baseline_store.rs",
             HERE.parent / "f7_store.rs", HERE.parent / "c1_store.rs"]
    files += sorted((ROOT / "src").glob("**/*.rs"))
    files += sorted((HERE / "src").glob("**/*.rs"))
    return {str(p.relative_to(ROOT)): sha(p) for p in files}


def command(*args: str) -> str:
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def plan(args):
    configurations = []
    def add(mode, engines, work, n, shards=256, threads=1, ops=None, tails=True):
        for phase in (["throughput", "latency"] if tails else ["throughput"]):
            count = args.tail_ops if phase == "latency" else (ops or args.throughput_ops)
            for engine in engines:
                configurations.append(dict(mode=mode,engine=engine,workload=work,keys=n,shards=shards,threads=threads,ops=count,phase=phase))
    if args.suite in ("all", "native"):
        for work in ["read","ttl-read","overwrite","tx2","ttl-tx2","mixed-ttl-tx2","renew","no-ttl-sweep","no-due-sweep","zero-sweep"]:
            add("native",ENGINES,work,args.keys)
        for shards in (16,256):
            add("native",ENGINES,"sparse-expire",args.keys,shards,ops=args.sparse_cycles)
            add("native",ENGINES,"dense-expire",args.dense_keys,shards,ops=args.dense_cycles,tails=False)
        for work in ["renew64","renew4096","cancel-rearm4096"]:
            add("payload",ENGINES,work,8192)
    if args.suite in ("all", "bytes"):
        for threads in (1,4):
            for work in ["read","mixed50","ttl-read"]:
                add("bytes",["f7","candidate","kevy"],work,args.keys,threads=threads)
    if args.suite in ("all", "life"):
        for work,n in [("owned64",args.life_keys),("inline4096",args.inline_keys)]:
            add("life",["f7","candidate"],work,n,ops=1,tails=False)
    if args.suite == "c2":
        engines=["f7","c1","candidate"]
        for work in ["read","ttl-read","tx2","ttl-tx2","mixed-ttl-tx2","tx8-read","tx32-read","ttl-tx32-read","no-ttl-sweep","no-due-sweep","sparse-expire"]:
            add("native",engines,work,args.keys,ops=args.sparse_cycles if work=="sparse-expire" else args.throughput_ops)
        for work in ["no-ttl-sweep","no-due-sweep"]:
            add("native",engines,work,args.keys,shards=16)
        add("native",engines,"zero-sweep",args.keys,tails=False)
        add("native",engines,"dense-expire",args.dense_keys,ops=args.dense_cycles,tails=False)
        for work in ["renew4096","cancel-rearm4096"]:
            add("payload",engines,work,8192)
        for work in ["read","mixed50","ttl-read"]:
            add("bytes",["f7","candidate","kevy"],work,args.keys,threads=4)
        add("life",["f7","candidate"],"owned64",args.life_keys,ops=1,tails=False)
    rng = random.Random(args.order_seed)
    tasks=[]
    for repeat in range(args.repeats):
        batch=[dict(c,repeat=repeat) for c in configurations]
        rng.shuffle(batch)
        tasks += batch
    for ordinal,task in enumerate(tasks): task["ordinal"]=ordinal
    return tasks


def nested(value: dict, *names: str):
    for name in names:
        if not isinstance(value, dict):
            return None
        value = value.get(name)
    return value


def summarize(rows: list[dict], output: Path):
    groups = {}
    metrics = {
        "operations_per_second": ("measurement", "operations_per_second"),
        "ns_per_operation": ("measurement", "ns_per_operation"),
        "cpu_ns_per_operation": ("measurement", "cpu_ns_per_operation"),
        "p95_ns": ("measurement", "latency", "p95_ns"),
        "p99_ns": ("measurement", "latency", "p99_ns"),
        "p999_ns": ("measurement", "latency", "p999_ns"),
        "populated_rss_kib": ("memory_populated", "rss_kib"),
        "populated_pss_kib": ("memory_populated", "pss_kib"),
        "after_rss_kib": ("measurement", "after", "rss_kib"),
        "after_pss_kib": ("measurement", "after", "pss_kib"),
        "lifetime_rss_peak_kib": ("measurement", "after", "lifetime_rss_peak_kib"),
    }
    keys = ["mode", "engine", "workload", "keys", "shards", "threads", "ops", "phase"]
    for row in rows:
        group = tuple(row["task"][k] for k in keys)
        groups.setdefault(group, []).append(row["observation"]["result"])
    with output.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=keys+["metric", "n", "min", "median", "max"])
        writer.writeheader()
        for group, values in sorted(groups.items()):
            for metric, path in metrics.items():
                samples = [v for result in values if (v := nested(result, *path)) is not None]
                if samples:
                    writer.writerow(dict(zip(keys, group), metric=metric, n=len(samples), min=min(samples),
                                         median=statistics.median(samples), max=max(samples)))
            if group[0] == "life":
                for phase in values[0]["stages"]:
                    name = phase["phase"]
                    for metric, path in [("elapsed_ns", ("elapsed_ns",)),
                                         ("process_cpu_ns", ("process_cpu_ns",)),
                                         ("rss_kib", ("memory", "rss_kib")),
                                         ("pss_kib", ("memory", "pss_kib")),
                                         ("lifetime_rss_peak_kib", ("memory", "lifetime_rss_peak_kib"))]:
                        samples = [sample for v in values for stage in v["stages"]
                                   if stage["phase"] == name and (sample := nested(stage, *path)) is not None]
                        if samples:
                            writer.writerow(dict(zip(keys, group), metric=f"{name}_{metric}", n=len(samples),
                                                 min=min(samples), median=statistics.median(samples), max=max(samples)))


def validate_histogram(stats):
    h=stats["histogram"]
    assert all(c>0 for x,c in h)
    assert all(h[i][0]<h[i+1][0] for i in range(len(h)-1))
    n=sum(c for x,c in h)
    assert n==stats["samples"]
    for name,a,b in [("p50_ns",1,2),("p95_ns",95,100),("p99_ns",99,100),("p999_ns",999,1000)]:
        if name=="p999_ns" and n<100_000:
            assert stats[name] is None
            continue
        rank=(n*a+b-1)//b
        total=0
        for x,c in h:
            total+=c
            if total>=rank:
                assert stats[name]==x,(name,stats[name],x)
                break
    assert stats["max_ns"]==h[-1][0]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--suite", choices=["all", "native", "bytes", "life", "c2"], default="all")
    parser.add_argument("--binary", type=Path, default=HERE / "target/release/nazo-ttl-bench")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--repeats", type=int, default=3)
    parser.add_argument("--keys", type=int, default=65536)
    parser.add_argument("--throughput-ops", type=int, default=1_000_000)
    parser.add_argument("--tail-ops", type=int, default=100_000)
    parser.add_argument("--sparse-cycles", type=int, default=20_000)
    parser.add_argument("--dense-keys", type=int, default=4096)
    parser.add_argument("--dense-cycles", type=int, default=64)
    parser.add_argument("--life-keys", type=int, default=65536)
    parser.add_argument("--inline-keys", type=int, default=4096)
    parser.add_argument("--order-seed", type=int, default=0x42_07_29)
    parser.add_argument("--cpus", default="0-8")
    parser.add_argument("--plan-only", action="store_true")
    parser.add_argument("--smoke", action="store_true", help="Explicitly label low-sample diagnostics; never production evidence")
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("repeats must be positive")
    if not args.smoke and args.tail_ops < 100_000:
        parser.error("formal tail pass needs >=100,000 samples per worker; use --smoke for diagnostics")
    tasks = plan(args)
    args.output.mkdir(parents=True, exist_ok=False)
    baseline = subprocess.check_output(["git", "show", f"{BASE}:src/store.rs"], cwd=ROOT)
    assert hashlib.sha256(baseline).hexdigest() == sha(HERE.parent.parent / "42-baseline-round7/baseline_store.rs"), "baseline is not exact pinned source"
    assert subprocess.check_output(["git", "show", "ac8f72426d1563c524b933df5c50b9980f461033:src/store.rs"], cwd=ROOT) == (HERE.parent / "f7_store.rs").read_bytes(), "F7 snapshot differs"
    assert subprocess.check_output(["git", "show", "7eb44e102a1e58f635c2f2cd539dae6bbca9cd10:src/store.rs"], cwd=ROOT) == (HERE.parent / "c1_store.rs").read_bytes(), "C1 snapshot differs"
    source = source_map()
    # A stable hash alone cannot show that an ELF was built from the recorded source.
    # Build under the same shared lock, then bind source-before/source-after and actual output.
    build_argv = ["/home/agent/.cargo/bin/cargo", "+1.100.0", "build", "--release", "--locked", "--offline",
                  "--manifest-path", str(HERE / "Cargo.toml")]
    build_env = os.environ.copy()
    build_env["CARGO_HOME"] = "/workspace/scratch/f24e11454917/toolchain/cargo"
    build_env["CARGO_TARGET_DIR"] = str(HERE / "target")
    with open("/tmp/nazo-state-round5-timing.lock", "a") as build_lock:
        print("waiting for shared measurement lock to build", flush=True)
        fcntl.flock(build_lock, fcntl.LOCK_EX)
        build = subprocess.run(build_argv, cwd=ROOT, env=build_env, capture_output=True, text=True)
        (args.output / "build.log").write_text(build.stdout + build.stderr)
        assert build.returncode == 0, "build failed; log preserved"
        assert source_map() == source, "source changed during build"
        expected_binary = HERE / "target/release/nazo-ttl-bench"
        assert args.binary.resolve() == expected_binary.resolve(), "runner requires its own build artifact"
        build_receipt = {"argv": build_argv, "cargo_home": build_env["CARGO_HOME"],
                         "source_before": source, "source_after": source_map(),
                         "build_environment": {k: build_env.get(k) for k in ["CARGO_TARGET_DIR", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTC_WRAPPER", "CARGO_BUILD_TARGET"]},
                         "binary_sha256": sha(args.binary), "build_log_sha256": sha(args.output / "build.log")}
        (args.output / "build-receipt.json").write_text(json.dumps(build_receipt, indent=2)+"\n")
    manifest = {
        "schema": 1, "started_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "label": "smoke" if args.smoke else "exploratory shared-guest measurement",
        "baseline_commit": BASE, "git_head": command("git", "rev-parse", "HEAD"),
        "source_sha256": source, "build_receipt_sha256": sha(args.output / "build-receipt.json"),
        "binary": str(args.binary.resolve()), "binary_sha256": sha(args.binary),
        "rustc": command("/home/agent/.cargo/bin/rustc", "+1.100.0", "--version", "--verbose"),
        "parameters": {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()},
        "uname": platform.uname()._asdict(),
        "cpuinfo": Path("/proc/cpuinfo").read_text(),
        "tasks": tasks, "expected_rows": len(tasks),
        "limits": ["No physical CPU exclusivity, NUMA topology, or PMU validation",
                   "Separate closed-loop throughput and service-latency processes, not fixed-arrival SLO",
                   "Native and byte-path APIs carry different semantic scopes; Kevy participates only in byte paths",
                   "RSS/PSS are endpoints; VmHWM includes setup, warmup, and tracing",
                   "Dense expiry and lifecycle use full batches and do not claim P99.9",
                   "Exact nanosecond histograms retained, including every observation, to independently recompute nearest-rank quantiles"],
    }
    (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2)+"\n")
    if args.plan_only:
        print(json.dumps({"planned_rows": len(tasks), "plan": str(args.output / "manifest.json")}))
        return
    with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
        print("waiting for shared measurement lock to run", flush=True)
        fcntl.flock(lock, fcntl.LOCK_EX)
        rows = []
        with (args.output / "runs.jsonl").open("x") as stream:
            for task in tasks:
                assert source_map() == source, "source changed after freeze; preserve partial results and start a new named campaign"
                assert sha(args.binary) == manifest["binary_sha256"], "measured ELF changed"
                argv = ["taskset", "-c", args.cpus, str(args.binary.resolve()), task["mode"], task["engine"],
                        task["workload"], str(task["keys"]), str(task["shards"]), str(task["threads"]),
                        str(task["ops"]), task["phase"]]
                completed = subprocess.run(argv, cwd=ROOT, capture_output=True, text=True)
                if completed.returncode:
                    failure = {"task": task, "argv": argv, "returncode": completed.returncode,
                               "stdout": completed.stdout, "stderr": completed.stderr}
                    (args.output / "failure.json").write_text(json.dumps(failure, indent=2)+"\n")
                    raise RuntimeError(f"failed task {task['ordinal']}; partial results preserved, never auto-retried")
                try:
                    observation = json.loads(completed.stdout)
                    for name in ("mode", "engine", "workload", "keys", "shards", "threads", "phase"):
                        assert observation[name] == task[name], (name, task)
                    assert observation["ops_per_worker"] == task["ops"]
                    if task["mode"] != "life":
                        measured = observation["result"]["measurement"]
                        expected_ops = task["ops"] * task["threads"]
                        assert measured["operations"] == expected_ops
                        if task["phase"] == "latency":
                            assert measured["latency"]["samples"] == expected_ops
                            validate_histogram(measured["latency"])
                            if not args.smoke:
                                assert measured["latency"]["p999_ns"] is not None
                            for worker in measured.get("workers", []):
                                assert worker["latency"]["samples"] == task["ops"]
                                validate_histogram(worker["latency"])
                                if not args.smoke:
                                    assert worker["latency"]["p999_ns"] is not None
                        else:
                            assert measured["latency"] is None
                except Exception as error:
                    failure = {"task": task, "argv": argv, "returncode": completed.returncode,
                               "stdout": completed.stdout, "stderr": completed.stderr,
                               "validation_error": repr(error)}
                    (args.output / "failure.json").write_text(json.dumps(failure, indent=2)+"\n")
                    raise
                row = {"task": task, "argv": argv, "observation": observation, "stderr": completed.stderr}
                stream.write(json.dumps(row, separators=(",", ":"))+"\n")
                stream.flush()
                rows.append(row)
                if len(rows) % 10 == 0 or len(rows) == len(tasks):
                    print(f"completed {len(rows)}/{len(tasks)}", flush=True)
        assert source_map() == source
        summarize(rows, args.output / "summary.csv")
        receipt = {"completed_rows": len(rows), "expected_rows": len(tasks), "all_exact_state_checks": "passed in each child",
                   "source_unchanged": True, "binary_sha256": manifest["binary_sha256"],
                   "runs_sha256": sha(args.output / "runs.jsonl"), "summary_sha256": sha(args.output / "summary.csv"),
                   "completed_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}
        (args.output / "receipt.json").write_text(json.dumps(receipt, indent=2)+"\n")


if __name__ == "__main__":
    main()
