#!/usr/bin/env python3
"""Serial full-path observations with frozen inputs, exact oracles and durable logs."""
import argparse
import fcntl
import gzip
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import signal
import subprocess
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
ELF = Path("/tmp/nazo42-r8-external-target/release/nazo-complete-r8-bench")
SERVERS = {
    "redis": Path("/workspace/scratch/7aa62d3af272/redis-8.12.0/src/redis-server"),
    "valkey": Path("/workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server"),
}
ENGINES = ["baseline", "f7", "nazo", "kevy", "redis", "valkey"]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def sources():
    paths = list((ROOT / "src").glob("*.rs")) + list((HERE / "bench/src").glob("*.rs"))
    paths += [ROOT / "Cargo.toml", ROOT / "Cargo.lock", HERE / "bench/Cargo.toml",
              HERE / "bench/Cargo.lock", HERE / "bench/rust-toolchain.toml",
              HERE / "audit/control_store.rs", HERE / "run_external.py",
              ROOT / "research/42-baseline-round7/baseline_store.rs",
              ROOT / "benchmarks/src/kevy_reference.rs", ROOT / "benchmarks/src/resources.rs"]
    return {str(p.relative_to(ROOT)): sha(p) for p in sorted(paths)}


def plan_for(suite):
    plan = []
    for repetition in range(3):
        block = []

        def add(engine, work, workers, phase, shards=256, pipeline=1, mode="memory", io_threads=1):
            # Longer server latency passes target enough individual observations.
            seconds = 8 if phase == "latency" and engine in SERVERS else 2
            if mode == "durable":
                # Predeclared finite durations, not reruns selected from observed speed.
                seconds = (90 if workers == 1 else 50) if phase == "latency" else 3
            block.append(dict(rep=repetition, engine=engine, workload=work, threads=workers,
                              phase=phase, shards=shards, pipeline=pipeline, mode=mode, io_threads=io_threads,
                              keys=1024 if mode == "durable" else 65536, seconds=seconds,
                              seed=0x42080000 + repetition))

        if suite == "primary":
            for engine in ENGINES:
                for work in ["read", "changing_write", "mixed50", "churn", "tx2"]:
                    for workers in [1, 4]:
                        for phase in ["throughput", "latency"]:
                            add(engine, work, workers, phase)
        elif suite == "maintenance":
            for engine in ["nazo", "kevy", "redis", "valkey"]:
                for phase in ["throughput", "latency"]:
                    add(engine, "ttl_read", 4, phase)
            for work in ["read", "mixed50"]:
                for workers in [1, 4]:
                    add("generator", work, workers, "throughput")
        elif suite == "tuning":
            for engine in ["baseline", "f7", "nazo", "kevy"]:
                for shards in [1, 16]:
                    for phase in ["throughput", "latency"]:
                        add(engine, "tx2", 4, phase, shards=shards)
                for phase in ["throughput", "latency"]:
                    add(engine, "read", 4, phase, shards=64)
        elif suite == "pipeline":
            for engine in ["redis", "valkey"]:
                for work in ["read", "write"]:
                    for phase in ["throughput", "latency"]:
                        for io_threads in [1, 4]:
                            add(engine, work, 4, phase, pipeline=32, io_threads=io_threads)
        elif suite == "durable":
            for engine in ["nazo", "kevy", "redis", "valkey"]:
                for workers in [1, 4]:
                    for phase in ["throughput", "latency"]:
                        add(engine, "changing_write", workers, phase, mode="durable")
        else:
            raise ValueError(suite)
        random.Random(420800 + repetition).shuffle(block)
        plan.extend(block)
    return plan


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--suite", choices=["primary", "maintenance", "tuning", "pipeline", "durable"], required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--plan-only", action="store_true")
    p.add_argument("--qualification", type=Path, default=HERE / "bench/qualification-final.json")
    args = p.parse_args()
    plan = plan_for(args.suite)
    args.output.mkdir(parents=True, exist_ok=False)
    manifest = {"suite": args.suite, "runs": plan, "affinity": [0, 1, 2, 3, 4],
                "server_io_threads_default": 1, "pipeline_io_thread_controls": [1, 4],
                "payload_bytes": 64, "warmup_seconds": 0.25,
                "method": "three retained shuffled blocks, no speed-selected reruns; TCP and in-process tiers explicit"}
    (args.output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    if args.plan_only:
        print(json.dumps({"runs": len(plan), "scheduled_measurement_seconds": sum(i["seconds"] for i in plan)}))
        return
    frozen = sources()
    qualification = json.loads(args.qualification.read_text())
    build_path = HERE / "bench/build-final.json"
    build = json.loads(build_path.read_text())
    assert qualification["all_passed"] and len(qualification["cases"]) == qualification["expected_cases"] == 64
    assert all(frozen[path] == digest for path, digest in qualification["input_sources"].items()), "qualification source changed"
    assert sha(ELF) == qualification["binary_sha256"]["benchmark"], "qualification executable changed"
    assert build["binary_sha256"] == sha(ELF) and build["source_before"] == build["source_after"]
    assert build["qualification_sha256"] == sha(args.qualification) and build["qualification_exit"] == 0
    identity = {"source_sha256": frozen, "elf_sha256": sha(ELF), "elf": str(ELF),
                "server_sha256": {name: sha(path) for name, path in SERVERS.items()},
                "qualification_sha256": sha(args.qualification),
                "build_receipt_sha256": sha(build_path), "rustc": build["rustc"],
                "head": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()}
    assert all(identity["server_sha256"][name] == qualification["binary_sha256"][name] for name in SERVERS)
    (args.output / "source-receipt.json").write_text(json.dumps(identity, indent=2) + "\n")
    data_root = ROOT.parent / "round8-durable-data"
    data_root.mkdir(exist_ok=True)
    # The observation stream is a small temporary file. Database files remain on
    # the recorded workspace volume; no tmpfs substitution for persistence.
    live = Path(f"/tmp/nazo42-r8-{args.suite}-observations.jsonl")
    rows = 0
    print(f"waiting for shared timing lock; {args.suite} has {len(plan)} runs", flush=True)
    with open("/tmp/nazo-state-round5-timing.lock", "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        print("timing lock acquired", flush=True)
        with live.open("x") as stream:
            for index, item in enumerate(plan, 1):
                assert sources() == frozen and sha(ELF) == identity["elf_sha256"], "frozen source or executable changed"
                minimum_free = (512 if item["mode"] == "durable" else 160) * 1024 * 1024
                while shutil.disk_usage(data_root).free < minimum_free:
                    print("waiting for workspace free space; no engine started", flush=True)
                    time.sleep(10)
                argv = [str(ELF), "--engine", item["engine"], "--workload", item["workload"],
                        "--mode", item["mode"], "--pass", item["phase"], "--threads", str(item["threads"]),
                        "--shards", str(item["shards"]), "--keys", str(item["keys"]), "--payload", "64",
                        "--seconds", str(item["seconds"]), "--warmup", "0.25", "--seed", str(item["seed"]),
                        "--pipeline", str(item["pipeline"]), "--io-threads", str(item["io_threads"]), "--maintenance-ms", "100",
                        "--directory", str(data_root)]
                if item["engine"] in SERVERS:
                    assert sha(SERVERS[item["engine"]]) == identity["server_sha256"][item["engine"]]
                    argv += ["--server", str(SERVERS[item["engine"]])]
                started = time.time()
                child = subprocess.Popen(argv, cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                         start_new_session=True,
                                         preexec_fn=lambda: os.sched_setaffinity(0, {0, 1, 2, 3, 4}))
                timed_out = False
                try:
                    stdout, stderr = child.communicate(timeout=item["seconds"] + 300)
                except subprocess.TimeoutExpired:
                    # This session contains only this observation and its owned
                    # disposable server, never an existing user's process.
                    timed_out = True
                    try:
                        os.killpg(child.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass
                    stdout, stderr = child.communicate()
                row = {"index": index, **item, "argv": argv, "returncode": child.returncode,
                       "wall_started_unix": started, "process_seconds": time.time() - started,
                       "timed_out": timed_out, "stdout": stdout, "stderr": stderr}
                stream.write(json.dumps(row, separators=(",", ":")) + "\n")
                stream.flush()
                os.fsync(stream.fileno())
                if child.returncode or timed_out:
                    (args.output / "failure.json").write_text(json.dumps(row, indent=2) + "\n")
                    raise SystemExit(f"run {index} failed; retained output: {stderr}")
                decoded = json.loads(stdout)
                assert decoded["result"]["oracle"].get("passed", item["engine"] == "generator")
                m = decoded["result"]["measurement"]
                rows += 1
                print(f"{index}/{len(plan)} {item['engine']} {item['workload']} {item['threads']}w {item['phase']} "
                      f"ops={m['operations']} rate={m['operations_per_second']:.1f} samples={m['latency']['samples']}", flush=True)
        raw = live.read_bytes()
        (args.output / "runs.jsonl.gz").write_bytes(gzip.compress(raw, mtime=0))
        (args.output / "receipt.json").write_text(json.dumps({"completed_rows": rows,
            "expected_rows": len(plan), "runs_sha256": hashlib.sha256(raw).hexdigest(),
            **identity, "all_completed_commands_succeeded": True}, indent=2) + "\n")


if __name__ == "__main__":
    main()
