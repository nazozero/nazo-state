#!/usr/bin/env python3
"""Interleave engines and preserve exact commands for a reproducible study phase."""
import argparse
import hashlib
import itertools
import json
from pathlib import Path
import random
import subprocess
import time

workloads = ["read", "mixed50", "write", "ttl_read", "churn", "nx", "incr", "txn"]
p = argparse.ArgumentParser()
p.add_argument("--phase", choices=["core", "oversubscribed", "hot", "durable", "large", "pipeline", "paced", "read-best", "txn-tuning", "inline"], required=True)
p.add_argument("--binary", default="benchmarks/target/release/nazo-state-bench")
p.add_argument("--output", required=True)
p.add_argument("--engines", help="default nazo,kevy,valkey; inline phase defaults to nazo-inline,kevy,valkey")
p.add_argument("--nazo-shards", type=int, default=1024)
p.add_argument("--kevy-shards", type=int, default=1024)
p.add_argument("--shard-config", help="JSON file: engine -> workload -> shard count or worker-count mapping; '*' is a fallback")
p.add_argument("--plan-only", action="store_true", help="write the command/source manifest without launching benchmarks")
p.add_argument("--io-threads", type=int, default=4)
p.add_argument("--cpus", default="0-7")
p.add_argument("--seconds", type=float, default=3)
p.add_argument("--warmup", type=float, default=1)
p.add_argument("--rounds", type=int, default=3)
p.add_argument("--valkey-server", required=True)
p.add_argument("--directory", default="benchmarks/work")
a = p.parse_args()

def valid_shards(value):
    return type(value) is int and 0 < value <= 65536 and value & (value - 1) == 0


if not all(valid_shards(n) for n in (a.nazo_shards, a.kevy_shards)):
    p.error("shards must be a power of two in 1..=65536")
shard_config = {}
if a.shard_config:
    try:
        shard_config = json.loads(Path(a.shard_config).read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        p.error(f"cannot read shard configuration: {error}")
    if not isinstance(shard_config, dict) or set(shard_config) - {"nazo", "nazo-inline", "kevy"}:
        p.error("shard configuration must map nazo/kevy to workloads")
    for engine, entries in shard_config.items():
        if not isinstance(entries, dict) or set(entries) - set(workloads):
            p.error(f"invalid workload mapping for {engine}")
        for workload, setting in entries.items():
            valid = valid_shards(setting)
            if isinstance(setting, dict):
                valid = all((workers == "*" or (workers.isdecimal() and int(workers) > 0 and str(int(workers)) == workers))
                            and valid_shards(shards) for workers, shards in setting.items())
            if not valid:
                p.error(f"invalid shard setting for {engine}/{workload}")

selected_engines = (a.engines or ("nazo-inline,kevy,valkey" if a.phase == "inline" else "nazo,kevy,valkey")).split(",")
if set(selected_engines) - {"nazo", "nazo-inline", "kevy", "valkey"} or len(set(selected_engines)) != len(selected_engines):
    p.error("engines must be distinct members of nazo,nazo-inline,kevy,valkey")
if "nazo-inline" in selected_engines and a.phase != "inline":
    p.error("use the separately labelled inline phase for fixed-size native values")
if a.phase in ("pipeline", "read-best", "txn-tuning"):
    eligible = {"pipeline": {"valkey"}, "read-best": {"nazo", "kevy"}, "txn-tuning": {"kevy"}}[a.phase]
    selected_engines = [engine for engine in selected_engines if engine in eligible]
if not selected_engines:
    p.error("no selected engine supports this study phase")


def shards_for(engine, case):
    # The two diagnostic phases fix their advertised shard counts. Otherwise,
    # a worker-specific preset overrides its '*' fallback and the CLI default.
    if "shards" in case:
        return case["shards"]
    if a.phase == "read-best":
        return {"nazo": 256, "kevy": 64}[engine]
    default = {"nazo": a.nazo_shards, "nazo-inline": a.nazo_shards, "kevy": a.kevy_shards, "valkey": 1}[engine]
    setting = shard_config.get(engine, {}).get(case["workload"], default)
    if isinstance(setting, dict):
        return setting.get(str(case["threads"]), setting.get("*", default))
    return setting


root = Path(__file__).resolve().parents[2]
source_paths = [root / name for name in ("Cargo.toml", "Cargo.lock", "benchmarks/Cargo.toml", "benchmarks/Cargo.lock", "benchmarks/build.rs")]
source_paths += sorted((root / "src").glob("*.rs"))
source_paths += sorted((root / "benchmarks/src").rglob("*.rs"))
source_hashes = {str(path.relative_to(root)): hashlib.sha256(path.read_bytes()).hexdigest() for path in source_paths}
source_digest = hashlib.sha256(json.dumps(source_hashes, sort_keys=True).encode()).hexdigest()
binary_digest = hashlib.sha256(Path(a.binary).read_bytes()).hexdigest()

cases = []
if a.phase == "core":
    cases = [dict(workload=w, threads=t) for w, t in itertools.product(workloads, [1, 2, 4, 8])]
elif a.phase == "inline":
    cases = [dict(workload=w, threads=t) for w, t in itertools.product(["read", "mixed50", "write"], [1, 2, 4, 8])]
elif a.phase == "oversubscribed":
    cases = [dict(workload=w, threads=t) for w, t in itertools.product(["read", "mixed50", "write"], [16, 32])]
elif a.phase == "hot":
    cases = [dict(workload=w, threads=8, distribution="hot", hot_keys=h) for w, h in itertools.product(["read", "mixed50", "incr", "nx"], [1, 64])]
elif a.phase == "durable":
    cases = [dict(workload=w, threads=t, mode="durable", keys=1024) for w, t in itertools.product(["write", "churn", "incr"], [1, 8])]
elif a.phase == "large":
    cases = [dict(workload=w, threads=8, keys=1048576, payload=256) for w in ["read", "mixed50", "write"]]
elif a.phase == "pipeline":
    cases = [dict(workload=w, threads=8, pipeline=n, io_threads=io)
             for w, n, io in itertools.product(["read", "write"], [1, 32, 128], [1, 4, 8])]
elif a.phase == "paced":
    cases = [dict(workload="mixed50", threads=8, target_rate=r, sample_every=1) for r in [50000, 100000, 250000, 1000000]]
elif a.phase == "read-best":
    cases = [dict(workload="read", threads=t) for t in [1, 2, 4, 8]]
elif a.phase == "txn-tuning":
    cases = [dict(workload="txn", threads=t, shards=s) for t, s in itertools.product([1, 8], [1, 64, 1024])]

tasks = []
for round_index in range(a.rounds):
    ordered = list(cases)
    random.Random(20261128 + round_index).shuffle(ordered)
    for case_index, case in enumerate(ordered):
        engines = list(selected_engines)
        rotation = (round_index + case_index) % len(engines)
        engines = engines[rotation:] + engines[:rotation]
        for engine in engines:
            options = dict(engine=engine, shards=shards_for(engine, case),
                           keys=65536, payload=64, seconds=a.seconds, warmup=a.warmup, repetitions=1,
                           io_threads=a.io_threads, sample_every=1 if engine == "valkey" or a.phase in ("durable", "txn-tuning") else 64,
                           seed=0x4E415A4F53544154 + round_index * 100003,
                           ttl_ms=20, maintenance_ms=100, directory=a.directory, valkey_server=a.valkey_server)
            options.update(case)
            command = [a.binary]
            for key, value in options.items():
                command += ["--" + key.replace("_", "-"), str(value)]
            if a.cpus:
                command = ["taskset", "-c", a.cpus] + command
            tasks.append(dict(phase=a.phase, round=round_index, options=options, command=command))

output = Path(a.output)
output.parent.mkdir(parents=True, exist_ok=True)
manifest = output.with_suffix(".commands.json")
manifest.write_text(json.dumps(dict(arguments=vars(a), shard_config=shard_config, source_files_sha256=source_hashes,
                                    source_digest=source_digest, binary_sha256=binary_digest,
                                    study_script_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                                    tasks=tasks), indent=2) + "\n")
if a.plan_only:
    print(f"Prepared {len(tasks)} commands in {manifest}; no benchmark process started", flush=True)
    raise SystemExit(0)
started = time.monotonic()
with output.open("w") as rows:
    for index, task in enumerate(tasks):
        command = task["command"]
        print(f"{index + 1}/{len(tasks)} {a.phase} round={task['round']} " + " ".join(command[3:10]), flush=True)
        process = subprocess.run(command, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        # Keep even failed rows before interpreting status, so failures cannot disappear.
        for line in process.stdout.splitlines():
            try:
                result = json.loads(line)
            except json.JSONDecodeError:
                output.with_suffix(".failure.stdout.txt").write_text(process.stdout)
                output.with_suffix(".failure.stderr.txt").write_text(process.stderr)
                raise
            result["study_phase"] = a.phase
            result["study_round"] = task["round"]
            result["study_case"] = index
            result["study_source_digest"] = source_digest
            result["study_binary_sha256"] = binary_digest
            rows.write(json.dumps(result, separators=(",", ":")) + "\n")
            rows.flush()
            if result.get("harness_version", 1) < 2:
                raise SystemExit("study requires the corrected independent worker streams (harness v2)")
            if result["measurement"]["errors"] or not result["measurement"]["invariant_ok"]:
                raise SystemExit("recorded benchmark failure; inspect " + str(output))
        if process.returncode:
            output.with_suffix(".failure.txt").write_text(process.stderr)
            raise SystemExit(process.returncode)
        if not process.stdout.strip():
            raise SystemExit("benchmark returned no measurement")
print(f"Completed {len(tasks)} measurements in {time.monotonic() - started:.1f}s", flush=True)
