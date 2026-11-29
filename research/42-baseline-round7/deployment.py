#!/usr/bin/env python3
"""Bounded deployment/ack-sync diagnostics using the existing benchmark executable.

This is a 108-process diagnostic, not an equivalence or general engine victory
claim. See the README emitted with each plan. --plan-only executes no engine,
server, compiler, or performance workload. A measured run requires the parent's
source-before/source-after/ELF build receipt and the shared timing lock.
"""
from __future__ import annotations
import argparse
import csv
import fcntl
import hashlib
import json
import os
from pathlib import Path
import random
import signal
import statistics
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SOURCE = "b1a529b0fc13b23823af0c8e9f7706a549172fe3"
SERVER_PINS = {
    "valkey": {"version": "9.2.1", "sha256": "8cc017f08079d4561883d5e6bf5302f85e22ec420c9456dd659776a881db4937"},
    "redis": {"version": "8.12.0", "sha256": "cbe53b6da9309e370f02eb197193bf0590b9840d2222561c22b934df4e8d2164", "source_short_commit": "215f2e33"},
}
README = """# External deployment and synchronous-ack diagnostics

This finite plan reuses the existing `nazo-state-bench` unchanged. It measures
Nazo, Kevy Embedded 7.0.0, Valkey 9.2.1 and Redis 8.12.0. Redis uses the existing
RESP adapter's `--engine valkey --valkey-server REDIS_PATH`; wrapper `reference`
fields identify it as Redis. The unmodified raw report still names the adapter
`valkey`; that field must not be used as the product identity.

The default plan has 108 serial fresh processes: memory read/write/mixed50,
1/4 workers, four engines, three rounds (72); memory pipeline 32 read/write,
4 workers, two servers, three rounds (12); synchronous durable write,
1/4 workers, four engines, three rounds (24). Memory measures 2 seconds after
0.25 second warmup, durable 1 second after 0.1 second warmup. Memory uses 65,536
keys; durable uses 256 to avoid benchmarking a large serial fsync setup.
All use 16-byte keys and 64-byte values. The existing maintenance setting is
100ms, which maps server `hz` to its ordinary 10Hz; these non-TTL workloads
start no embedded maintenance loop. Each repetition gets a distinct fixed
seed, shared across implementations, and a deterministic shuffled configuration
order. Every run has a new dedicated directory. Completed slow/failed runs are
never automatically repeated or replaced. A failure stops this campaign and
preserves all earlier rows and the failing child's stdout/stderr.

## What this actually measures

Every measured operation is latency-sampled (`--sample-every 1`). Throughput
therefore includes per-operation timing and histogram work; it is not an
uninstrumented throughput pass. Latency is closed-loop service duration, not a
fixed-arrival SLO. Pipeline samples cover an entire 32-request batch, while its
throughput denominator is completed requests. Batch percentiles are never
renamed as request percentiles or divided by 32. P99.9 is published only when
that run has at least 100,000 latency observations. Below that threshold the
normalized result is null; the original histogram value remains untouched in
the raw observation for provenance. A cross-repeat percentile summary requires
all repetitions to meet the threshold.

The original runner records the benchmark client process plus its directly
managed server PID, including each process's threads. It does not recursively
sample arbitrary descendants. CPU comes from `/proc` CPU tick differences, not
hardware PMU cycles. Reported CPU/op uses client-plus-server CPU divided by
completed operations. Memory includes the workload generator/client, server
when present, and runtime overhead. RSS/PSS are 100ms samples/endpoints; peaks
are sampled peaks, not exact maximum live allocation. Embedded engines have no
separate server PID. The pipeline scenario is reported separately to expose the
server transport/dispatch tradeoff. Sequential scenarios retain one server
I/O thread. Pipeline scenarios request four client workers and `--io-threads 4`.
Client and server, including any helper threads, inherit the same configured
cpuset (default 0-8). This is neither a strict live-thread count nor evidence
of CPU topology, exclusive physical reservation, or a separate server budget.

## Synchronous acknowledgement boundary

The frozen adapter uses `DurableStore` for Nazo, `AppendFsync::Always` for Kevy,
and `appendonly yes`, `appendfsync always`, `no-appendfsync-on-rewrite no` for
both servers. Memory mode is explicitly separate. Operation errors, rejected
commands, startup rejections, a mismatch with the requested harness mode/config,
or missing required observed CPU/RSS/PSS stop the campaign. The wrapper offers
no unsynced fallback. These policies are established by the frozen adapter
source and launch arguments; the wrapper does not issue CONFIG GET readback or
trace synchronization syscalls. It times successful acknowledgements under the
configured synchronous policies, without proving every server-side fsync order.
It does not inject I/O failures, power loss, or crash/recovery histories, and
does not establish cross-engine durable transaction equivalence.

All durable directories are under the explicitly recorded workspace data root,
not `/tmp`. The enclosing mount is captured from `/proc/self/mountinfo`; an
ext4/overlay/tmpfs label does not prove physical media or power-loss durability.
The shared guest and underlying virtualized storage make these integration
observations, not a validated storage-device benchmark.

## Correctness and provenance limits

The inherited harness writes the same `x` payload to every key and consumes
read length/endpoints in a checksum, without checking that checksum against an
expected value or payload. For these byte workloads its final invariant is
absence of operation errors. An incorrect nonempty payload can therefore pass.
It does not verify each key's distinct final payload, replay an independent
exact-state oracle, or prove concurrent linearizability. Its correctness claim
is deliberately weaker than the separate round-7 same-ELF byte harness. Native
arbitrary values, exact-TTL reclamation, owned non-Clone extraction and full
transactions are outside this external diagnostic. Do not call these numbers
proof of a universal win under fully equivalent semantics.

The script requires a fresh build receipt binding the exact mainbench source
map before/after a Rust 1.100.0 build to the measured ELF. Source bytes and the executables used by the current
child are rechecked before each child; server version output and binary
hashes are recorded. The three-round plan, all successful raw reports, all
stderr, failures, normalized metrics, and a completion receipt are retained.
The local timing lock excludes other cooperating campaigns but does not prove
physical host exclusivity, NUMA placement or PMU availability.
"""


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def git(*args: str) -> bytes:
    return subprocess.check_output(["git", *args], cwd=ROOT)


def measured_sources() -> dict[str, str]:
    files = [ROOT / "Cargo.toml", ROOT / "Cargo.lock", ROOT / "benchmarks/Cargo.toml",
             ROOT / "benchmarks/Cargo.lock", ROOT / "benchmarks/build.rs"]
    files += sorted((ROOT / "src").glob("**/*.rs"))
    files += sorted((ROOT / "benchmarks/src").glob("**/*.rs"))
    return {str(p.relative_to(ROOT)): digest(p) for p in files}


def parse_mount(path: Path) -> dict:
    """Longest enclosing mount; mount type is evidence, not a medium guarantee."""
    target = str(path.resolve())
    matches = []
    for line in Path("/proc/self/mountinfo").read_text().splitlines():
        left, right = line.split(" - ", 1)
        before, after = left.split(), right.split()
        mountpoint = before[4].replace("\\040", " ").replace("\\134", "\\")
        if target == mountpoint or target.startswith(mountpoint.rstrip("/") + "/"):
            matches.append((len(mountpoint), {"path": target, "mountpoint": mountpoint,
                           "filesystem": after[0], "source": after[1], "mount_options": before[5],
                           "super_options": after[2], "raw_mountinfo": line}))
    return max(matches, key=lambda row: row[0])[1] if matches else {"path": target, "unresolved": True}


def plan(args: argparse.Namespace) -> list[dict]:
    configs = []
    for reference in ("nazo", "kevy", "valkey", "redis"):
        for threads in (1, 4):
            for workload in ("read", "write", "mixed50"):
                configs.append(dict(scenario="memory", reference=reference, mode="memory", workload=workload,
                                    threads=threads, pipeline=1, io_threads=1, keys=args.keys, seconds=args.memory_seconds,
                                    warmup=args.memory_warmup))
            configs.append(dict(scenario="ack_sync", reference=reference, mode="durable", workload="write",
                                threads=threads, pipeline=1, io_threads=1, keys=args.durable_keys, seconds=args.durable_seconds,
                                warmup=args.durable_warmup))
    for reference in ("valkey", "redis"):
        for workload in ("read", "write"):
            configs.append(dict(scenario="pipeline32", reference=reference, mode="memory", workload=workload,
                                threads=4, pipeline=32, io_threads=4, keys=args.keys, seconds=args.memory_seconds,
                                warmup=args.memory_warmup))
    rng = random.Random(args.order_seed)
    tasks = []
    for repeat in range(args.repeats):
        batch = [dict(c, repeat=repeat, seed=args.seed + (repeat << 32)) for c in configs]
        rng.shuffle(batch)
        tasks.extend(batch)
    for ordinal, task in enumerate(tasks):
        task["ordinal"] = ordinal
    return tasks


def argv(args: argparse.Namespace, task: dict, data: Path) -> list[str]:
    engine = "valkey" if task["reference"] in SERVER_PINS else task["reference"]
    result = ["taskset", "-c", args.cpus, str(args.binary.resolve()), "--engine", engine,
              "--workload", task["workload"], "--mode", task["mode"], "--threads", str(task["threads"]),
              "--shards", "256", "--keys", str(task["keys"]), "--payload", "64", "--seconds", str(task["seconds"]),
              "--warmup", str(task["warmup"]), "--repetitions", "1", "--seed", str(task["seed"]),
              "--distribution", "uniform", "--sample-every", "1", "--maintenance-ms", "100", "--pipeline",
              str(task["pipeline"]), "--io-threads", str(task["io_threads"]), "--directory", str(data)]
    if task["reference"] in SERVER_PINS:
        result += ["--valkey-server", str(getattr(args, task["reference"]).resolve())]
    return result


def run_child(arguments: list[str]) -> dict:
    process = subprocess.Popen(arguments, cwd=ROOT, text=True, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, start_new_session=True)
    try:
        stdout, stderr = process.communicate(timeout=60)
    except BaseException:
        # Only the process group created for this exact benchmark child is ours.
        try:
            os.killpg(process.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        try:
            stdout, stderr = process.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            stdout, stderr = process.communicate()
        return {"returncode": process.returncode, "stdout": stdout, "stderr": stderr,
                "timeout_or_interruption": True}
    return {"returncode": process.returncode, "stdout": stdout, "stderr": stderr}


def normalized(task: dict, report: dict, args: argparse.Namespace) -> dict:
    c, m = report["config"], report["measurement"]
    adapter = "valkey" if task["reference"] in SERVER_PINS else task["reference"]
    expected = dict(engine=adapter, workload=task["workload"], mode=task["mode"], threads=task["threads"],
                    shards=256, keys=task["keys"], payload=64, repetitions=1, seed=task["seed"],
                    sample_every=1, maintenance_ms=100, pipeline=task["pipeline"], io_threads=task["io_threads"])
    for field, value in expected.items():
        assert c[field] == value, (field, c[field], value)
    assert c["seconds"] == task["seconds"] and c["warmup"] == task["warmup"]
    assert c["target_rate"] is None and c["hot"] is False
    assert report["rustc"].startswith("rustc 1.100.0 ") and report["kevy_version"] == "7.0.0"
    assert m["errors"] == 0 and m["first_error"] is None and m["invariant_ok"] is True
    operations = m["successful_operations"]
    assert operations > 0 and m["attempted_operations"] == operations
    quantiles = m["latency"]
    assert quantiles["samples"] * task["pipeline"] == operations
    assert 0 <= quantiles["p50_ns"] <= quantiles["p95_ns"] <= quantiles["p99_ns"] <= quantiles["p999_ns"] <= quantiles["max_sampled_ns"]
    expected_latency = "closed_loop_batch_completion" if task["pipeline"] > 1 else "closed_loop_service_time"
    assert m["latency_kind"] == expected_latency
    if task["reference"] in SERVER_PINS:
        assert m["server"] is not None
        assert Path(c["valkey_server"]).resolve() == getattr(args, task["reference"]).resolve()
        assert f"v={SERVER_PINS[task['reference']]['version']}" in report["valkey_version"]
    else:
        assert m["server"] is None
    # These are required observations for this diagnostic, not optional fill-ins.
    for role in ("client", "server"):
        metrics = m[role]
        if metrics is None:
            assert role == "server" and task["reference"] not in SERVER_PINS
            continue
        for field in ("cpu_seconds", "mean_cpu_cores"):
            assert metrics[field] is not None and metrics[field] >= 0, (role, field, metrics)
        for phase in ("before", "after", "sampled_peak"):
            for field in ("rss_kib", "pss_kib"):
                assert metrics[phase][field] is not None and metrics[phase][field] >= 0, (role, phase, field, metrics)
    for field in ("total_mean_cpu_cores", "sampled_total_peak_rss_kib", "sampled_total_peak_pss_kib"):
        assert m[field] is not None and m[field] >= 0, (field, m[field])
    cpu = m["client"]["cpu_seconds"]
    if m["server"] is not None:
        server_cpu = m["server"]["cpu_seconds"]
        cpu = cpu + server_cpu if cpu is not None and server_cpu is not None else None
    return {"reference": task["reference"], "operations_per_second": m["successful_operations_per_second"],
            "cpu_ns_per_completed_operation": None if cpu is None else cpu * 1e9 / operations,
            "total_mean_cpu_cores": m["total_mean_cpu_cores"],
            "sampled_peak_total_rss_kib": m["sampled_total_peak_rss_kib"],
            "sampled_peak_total_pss_kib": m["sampled_total_peak_pss_kib"],
            "latency_unit": "batch_of_32" if task["pipeline"] > 1 else "operation",
            "latency_samples": quantiles["samples"], "p95_ns": quantiles["p95_ns"], "p99_ns": quantiles["p99_ns"],
            "p999_ns": quantiles["p999_ns"] if quantiles["samples"] >= 100_000 else None,
            "p999_min_samples": 100_000, "completed_operations": operations}


def summary(rows: list[dict], output: Path, repeats: int) -> None:
    keys = ["scenario", "reference", "workload", "threads", "pipeline", "io_threads", "keys"]
    groups = {}
    for row in rows:
        groups.setdefault(tuple(row["task"][key] for key in keys), []).append(row["normalized"])
    metrics = ["operations_per_second", "cpu_ns_per_completed_operation", "total_mean_cpu_cores",
               "sampled_peak_total_rss_kib", "sampled_peak_total_pss_kib", "p95_ns", "p99_ns", "p999_ns"]
    with output.open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=keys + ["latency_unit", "metric", "valid_repetitions", "expected_repetitions", "min", "median", "max"])
        writer.writeheader()
        for group, results in sorted(groups.items()):
            for metric in metrics:
                values = [result[metric] for result in results if result[metric] is not None]
                complete = len(values) == repeats
                writer.writerow(dict(zip(keys, group), latency_unit=results[0]["latency_unit"], metric=metric,
                                     valid_repetitions=len(values), expected_repetitions=repeats,
                                     min=min(values) if values and (complete or metric != "p999_ns") else None,
                                     median=statistics.median(values) if complete else None,
                                     max=max(values) if values and (complete or metric != "p999_ns") else None))


def main() -> None:
    if not __debug__:
        raise RuntimeError("run with ordinary python3, without -O or PYTHONOPTIMIZE; validation assertions are required")
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--plan-only", action="store_true")
    p.add_argument("--build-receipt", type=Path)
    p.add_argument("--binary", type=Path, default=Path("/tmp/nazo42-main-target/release/nazo-state-bench"))
    p.add_argument("--valkey", type=Path, default=Path("/workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server"))
    p.add_argument("--redis", type=Path, default=Path("/workspace/scratch/7aa62d3af272/redis-8.12.0/src/redis-server"))
    p.add_argument("--data-root", type=Path, default=Path("/workspace/scratch/7aa62d3af272/r7-durable-data"))
    p.add_argument("--repeats", type=int, default=3)
    p.add_argument("--keys", type=int, default=65536)
    p.add_argument("--durable-keys", type=int, default=256)
    p.add_argument("--memory-seconds", type=float, default=2.0)
    p.add_argument("--memory-warmup", type=float, default=0.25)
    p.add_argument("--durable-seconds", type=float, default=1.0)
    p.add_argument("--durable-warmup", type=float, default=0.1)
    p.add_argument("--seed", type=int, default=0x4E415A4F53544154)
    p.add_argument("--order-seed", type=int, default=0x420711)
    p.add_argument("--cpus", default="0-8")
    args = p.parse_args()
    assert args.repeats > 0 and args.keys >= 2 and args.durable_keys >= 2
    assert args.memory_seconds > 0 and args.durable_seconds > 0
    assert args.memory_warmup >= 0 and args.durable_warmup >= 0
    assert str(args.data_root.resolve()).startswith("/workspace/"), "durable data must use the declared workspace mount"
    tasks = plan(args)
    args.output.mkdir(parents=True, exist_ok=False)
    (args.output / "README.md").write_text(README)
    manifest = {"schema": 1, "label": "deployment and synchronous-ack integration diagnostics",
                "declared_source_commit": SOURCE, "script_sha256": digest(Path(__file__)),
                "expected_rows": len(tasks), "tasks": tasks, "server_pins": SERVER_PINS,
                "parameters": {key: str(value) if isinstance(value, Path) else value for key, value in vars(args).items()},
                "storage_mount": parse_mount(args.data_root), "plan_only": args.plan_only}
    if args.plan_only:
        manifest["execution_prerequisites"] = ["finish the active same-ELF campaign", "fresh exact-source Rust 1.100.0 mainbench build receipt", "shared timing lock", "pinned server ELF/version checks"]
        (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
        print(json.dumps({"planned_rows": len(tasks), "manifest": str(args.output / "manifest.json"), "executed_workloads": 0}))
        return
    assert args.build_receipt is not None, "measured run requires the parent's fresh build receipt"
    with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        sources = measured_sources()
        for path, observed in sources.items():
            assert hashlib.sha256(git("show", f"{SOURCE}:{path}")).hexdigest() == observed, f"source changed since declared freeze: {path}"
        receipt = json.loads(args.build_receipt.read_text())
        assert receipt["source_before"] == receipt["source_after"] == sources, "build receipt does not match exact source map"
        binary_sha = digest(args.binary)
        assert receipt["binary_sha256"] == binary_sha, "build receipt ELF mismatch"
        executable_hashes = {"harness": binary_sha}
        servers = {}
        for name, pin in SERVER_PINS.items():
            binary = getattr(args, name)
            assert digest(binary) == pin["sha256"], f"{name} ELF differs from approved build"
            version = subprocess.check_output([str(binary), "--version"], text=True).strip()
            assert f"v={pin['version']}" in version, (name, version)
            executable_hashes[name] = pin["sha256"]
            servers[name] = {"path": str(binary.resolve()), "version_output": version, "binary_sha256": pin["sha256"]}
        manifest.update(source_sha256=sources, mainbench_binary_sha256=binary_sha,
                        build_receipt_sha256=digest(args.build_receipt), build_receipt=receipt, servers=servers,
                        git_head_at_launch=git("rev-parse", "HEAD").decode().strip(),
                        started_utc=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()))
        (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
        data_campaign = args.data_root / args.output.resolve().name
        data_campaign.mkdir(parents=True, exist_ok=False)
        rows = []
        with (args.output / "runs.jsonl").open("x") as stream:
            for task in tasks:
                assert measured_sources() == sources and digest(Path(__file__)) == manifest["script_sha256"], "source changed during campaign"
                assert digest(args.binary) == executable_hashes["harness"]
                if task["reference"] in SERVER_PINS:
                    assert digest(getattr(args, task["reference"])) == executable_hashes[task["reference"]]
                run_data = data_campaign / f"run-{task['ordinal']:03d}-{task['reference']}-{task['scenario']}"
                run_data.mkdir(exist_ok=False)
                arguments = argv(args, task, run_data)
                child = run_child(arguments)
                try:
                    assert child["returncode"] == 0 and not child.get("timeout_or_interruption"), child
                    report = json.loads(child["stdout"])
                    norm = normalized(task, report, args)
                except BaseException as error:
                    failure = {"task": task, "argv": arguments, **child, "validation_error": repr(error)}
                    (args.output / "failure.json").write_text(json.dumps(failure, indent=2) + "\n")
                    raise
                row = {"reference": task["reference"], "task": task, "argv": arguments,
                       "normalized": norm, "observation": report, "stderr": child["stderr"]}
                stream.write(json.dumps(row, separators=(",", ":")) + "\n")
                stream.flush()
                rows.append(row)
                # The inherited harness removes only its own unique subdirectory.
                # Keep any leftover data/logs; remove only this now-empty wrapper.
                if not any(run_data.iterdir()):
                    run_data.rmdir()
                print(f"completed {len(rows)}/{len(tasks)} {task['reference']} {task['scenario']} {task['workload']} t{task['threads']}", flush=True)
        assert measured_sources() == sources and digest(Path(__file__)) == manifest["script_sha256"]
        summary(rows, args.output / "summary.csv", args.repeats)
        complete = {"completed_rows": len(rows), "expected_rows": len(tasks), "all_child_checks": "passed",
                    "strong_exact_state_or_crash_equivalence": False, "source_unchanged": True,
                    "runs_sha256": digest(args.output / "runs.jsonl"), "summary_sha256": digest(args.output / "summary.csv"),
                    "completed_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}
        (args.output / "receipt.json").write_text(json.dumps(complete, indent=2) + "\n")
        if not any(data_campaign.iterdir()):
            data_campaign.rmdir()


if __name__ == "__main__":
    main()
