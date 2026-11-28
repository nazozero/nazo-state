#!/usr/bin/env python3
"""Run explicit scenario combinations sequentially and retain raw JSONL."""
import argparse
import itertools
import json
import subprocess

p = argparse.ArgumentParser()
p.add_argument("--binary", default="benchmarks/target/release/nazo-state-bench")
p.add_argument("--output", required=True)
p.add_argument("--append", action="store_true", help="append another explicitly selected scenario group")
p.add_argument("--engines", default="nazo,kevy,valkey")
p.add_argument("--workloads", default="read,mixed50,write,ttl_read,churn,nx,incr,txn")
p.add_argument("--threads", default="1,2,4,8")
p.add_argument("--shards", default="64,256,1024")
p.add_argument("--seconds", default="3")
p.add_argument("--warmup", default="1")
p.add_argument("--repetitions", default="3")
p.add_argument("--keys", default="65536")
p.add_argument("--payload", default="64")
p.add_argument("--mode", default="memory")
p.add_argument("--distribution", default="uniform")
p.add_argument("--sample-every", default="64")
p.add_argument("--io-threads", default="1", help="comma-separated Valkey I/O thread settings")
p.add_argument("--pipelines", default="1", help="comma-separated Valkey pipeline depths; depth >1 requires read/write")
p.add_argument("--valkey-server")
p.add_argument("--cpus", help="optional taskset CPU list, applied to the complete process tree")
a = p.parse_args()
with open(a.output, "a" if a.append else "w", encoding="utf-8") as result:
    for engine, workload, threads in itertools.product(a.engines.split(","), a.workloads.split(","), a.threads.split(",")):
        shards = ["1"] if engine == "valkey" else a.shards.split(",")
        io_values = a.io_threads.split(",") if engine == "valkey" else ["1"]
        pipeline_values = a.pipelines.split(",") if engine == "valkey" else ["1"]
        for shard, io_threads, pipeline in itertools.product(shards, io_values, pipeline_values):
            command = [a.binary, "--engine", engine, "--workload", workload, "--threads", threads, "--shards", shard, "--seconds", a.seconds, "--warmup", a.warmup, "--repetitions", a.repetitions, "--keys", a.keys, "--payload", a.payload, "--mode", a.mode, "--distribution", a.distribution, "--sample-every", a.sample_every, "--io-threads", io_threads, "--pipeline", pipeline]
            if a.valkey_server:
                command += ["--valkey-server", a.valkey_server]
            if a.cpus:
                command = ["taskset", "-c", a.cpus] + command
            print("Running", engine, workload, threads, shard, "io", io_threads, "pipeline", pipeline, flush=True)
            process = subprocess.run(command, text=True, stdout=subprocess.PIPE, check=False)
            invalid = False
            emitted = 0
            for line in process.stdout.splitlines():
                result.write(line + "\n")
                emitted += 1
                try:
                    row = json.loads(line)
                    invalid |= row["measurement"]["errors"] != 0 or not row["measurement"]["invariant_ok"]
                except (json.JSONDecodeError, KeyError, TypeError):
                    invalid = True
            result.flush()
            if process.returncode or invalid or emitted != int(a.repetitions):
                raise SystemExit(f"scenario failed; emitted rows retained in {a.output}: {command}")
