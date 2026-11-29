#!/usr/bin/env python3
"""Run fixed-count full durable paths under the project's shared timing lock."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import random
import shutil
import subprocess
import time


ROOT = Path(__file__).resolve().parents[2]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--receipt", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--data", type=Path, required=True)
    parser.add_argument("--plan", choices=["pilot", "main", "lifecycle"], default="pilot")
    parser.add_argument("--tag", required=True)
    parser.add_argument("--resume", action="store_true")
    parser.add_argument("--rounds", type=int)
    parser.add_argument("--ops", type=int)
    parser.add_argument("--keys", type=int)
    parser.add_argument("--redis", type=Path)
    parser.add_argument("--valkey", type=Path)
    parser.add_argument("--lock", type=Path, default=Path("/tmp/nazo-state-round5-timing.lock"))
    args = parser.parse_args()
    binary = args.binary.resolve()
    receipt = json.loads(args.receipt.read_text())
    binary_hash = digest(binary)
    assert receipt["elf_sha256"] == binary_hash
    args.output.mkdir(parents=True, exist_ok=args.resume)
    args.data.mkdir(parents=True, exist_ok=True)
    rounds = args.rounds or (3 if args.plan == "main" else 2)
    operations = args.ops or (100_000 if args.plan == "main" else 4_000)
    keys = args.keys or (16384 if args.plan == "lifecycle" else 256)
    if args.plan == "lifecycle" and args.ops is None:
        operations = 32768
    scenarios = [("write", 1, 64), ("write", 4, 64),
                 ("write", 4, 4096), ("tx2", 4, 64), ("mixed50", 4, 64)]
    if args.plan == "pilot":
        scenarios = [("write", 1, 64), ("write", 4, 64), ("write", 4, 4096)]
    if args.plan == "lifecycle":
        scenarios = [("write", 4, 64), ("write", 4, 4096)]
    plans = []
    for rep in range(rounds):
        block = scenarios.copy()
        random.Random(49000 + rep).shuffle(block)
        for workload, workers, payload in block:
            pair = ["baseline", "candidate"] if rep % 2 == 0 else ["candidate", "baseline"]
            groups = [pair]
            if args.plan == "main":
                assert args.redis and args.valkey, "main plan requires both reference binaries"
                groups += [["kevy"], ["redis"], ["valkey"]]
                random.Random(49010 + rep + payload + workers).shuffle(groups)
            for group in groups:
                for engine in group:
                    plans.append({"rep": rep, "engine": engine, "workload": workload,
                                  "workers": workers, "payload": payload, "ops": operations,
                                  "shards": 1 if engine == "kevy" and workload == "tx2" else 256,
                                  "checkpoint": args.plan == "lifecycle"})
    metadata = {"tag": args.tag, "plan": args.plan, "receipt": receipt,
                "runs": plans, "keys": keys, "affinity": sorted(os.sched_getaffinity(0))[:8],
                "lock": str(args.lock), "started_unix": time.time(),
                "p999_admission": "at least 100000 observations per run; finite-sample uncertainty remains",
                "selection": "all planned runs retained; pilot screens code changes, main is acceptance"}
    completed_count = 0
    if args.resume:
        previous = json.loads((args.output / "manifest.json").read_text())
        assert previous["runs"] == plans and previous["receipt"]["elf_sha256"] == binary_hash
        rows = [json.loads(line) for line in (args.output / "runs.jsonl").read_text().splitlines()]
        assert all(row["exit_code"] == 0 and row["case"] == plans[i] and row["index"] == i + 1
                   for i, row in enumerate(rows)), "resolve any retained failure before resuming"
        completed_count = len(rows)
    else:
        (args.output / "manifest.json").write_text(json.dumps(metadata, indent=2) + "\n")
    log = (args.output / "runs.jsonl").open("a" if args.resume else "w")
    for index, item in enumerate(plans, 1):
        if index <= completed_count:
            continue
        print(json.dumps({"waiting_for_timing_lock": index, "total": len(plans), "case": item}), flush=True)
        with args.lock.open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            assert digest(binary) == binary_hash, "binary changed during the experiment"
            estimated_log = (item["ops"] + keys + 1000) * (item["payload"] + 256) * (2 if item["workload"] == "tx2" else 1)
            assert shutil.disk_usage(args.data).free >= estimated_log + 128 * 1024**2, "insufficient space for the planned durable log"
            argv = [str(binary), "--engine", item["engine"], "--workload", item["workload"],
                    "--workers", str(item["workers"]), "--keys", str(keys), "--payload", str(item["payload"]),
                    "--ops", str(item["ops"]), "--warmup-ops", "1000", "--shards", str(item["shards"]),
                    "--directory", str(args.data.resolve())]
            if item["checkpoint"]:
                argv.append("--checkpoint")
            if item["engine"] in ["redis", "valkey"]:
                argv += ["--server", str(getattr(args, item["engine"]).resolve())]
            started = time.time()
            completed = subprocess.run(argv, cwd=ROOT, text=True, capture_output=True,
                                       timeout=600, preexec_fn=lambda: os.sched_setaffinity(0, set(metadata["affinity"])))
            row = {"index": index, "case": item, "tag": args.tag, "argv": argv,
                   "started_unix": started, "finished_unix": time.time(),
                   "exit_code": completed.returncode}
            if completed.returncode == 0:
                row["result"] = json.loads(completed.stdout)
            else:
                row.update(stdout=completed.stdout, stderr=completed.stderr)
            log.write(json.dumps(row, separators=(",", ":")) + "\n")
            log.flush()
        if completed.returncode:
            print(json.dumps(row), flush=True)
            raise SystemExit("failed full-path run retained; resolve before continuing")
        m = row["result"]["measurement"]
        print(json.dumps({"completed": index, "total": len(plans), "case": item,
                          "ops_per_second": m["operations_per_second"],
                          "p99_us": m["latency_ns"]["p99"] / 1000,
                          "cpu_us_per_op": m["cpu_ns_per_operation"] / 1000}), flush=True)
    log.close()
    (args.output / "COMPLETE.json").write_text(json.dumps({"runs": len(plans), "finished_unix": time.time(),
                                                          "elf_sha256": binary_hash}) + "\n")


if __name__ == "__main__":
    main()
