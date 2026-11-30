#!/usr/bin/env python3
"""Freeze a finite panel before any formal timing. Does not execute work."""
import hashlib
import json
from pathlib import Path
import random

HERE = Path(__file__).resolve().parents[1]
ROOT = HERE.parents[1]
cases = []

def case(name, mode, op, pattern, threads, ops, reads, size, payload="vec", keys=65536):
    cases.append(dict(name=name, mode=mode, operation=op, pattern=pattern,
                      threads=threads, ops=ops, reads=reads, size=size,
                      payload=payload, keys=keys, shards=256,
                      backends=["f8", "reverse", "candidate"] + (["kevy"] if mode == "bytes" else [])))

case("ordinary-mixed50-1", "bytes", "point", "uniform", 1, 400000, 50, 64)
case("ordinary-mixed20-8", "bytes", "point", "uniform", 8, 125000, 80, 64)
case("ordinary-mixed50-8", "bytes", "point", "uniform", 8, 125000, 50, 64)
case("ordinary-read-8", "bytes", "point", "uniform", 8, 125000, 100, 64)
case("keep-pair-vec64-hot", "native", "pair", "hot", 8, 50000, 50, 64)
for pattern, ops in [("hot", 50000), ("shard", 50000), ("uniform", 125000), ("disjoint", 125000)]:
    case("point-pair-vec64-"+pattern, "native", "pair-point", pattern, 8, ops, 50, 64)
case("point-overlap-vec64", "native", "overlap-point", "overlap", 8, 50000, 50, 64)
for pattern in ["hot", "disjoint"]:
    case("point-pair-inline4096-"+pattern, "native", "pair-point", pattern, 8, 50000, 50, 4096, "inline", 8192)
case("point-all256-scalar", "native", "all256-point", "uniform", 8, 30000, 50, 8, "scalar", 4096)
case("churn-vec64-uniform", "native", "txchurn", "uniform", 8, 50000, 50, 64)
case("pair-scalar-hot-write", "native", "pair", "hot", 8, 50000, 0, 8, "scalar")

jobs = []
for repeat in range(3):
    block = []
    for c in cases:
        for phase in ["throughput", "latency"]:
            for backend in c["backends"]:
                argv = [c["mode"], backend, c["operation"], c["pattern"], str(c["threads"]),
                        str(c["ops"]), str(c["reads"]), str(c["size"]), phase,
                        str(c["keys"]), str(c["shards"]), c["payload"]]
                block.append(dict(panel="normal", case=c["name"], repeat=repeat,
                                  backend=backend, phase=phase, binary="bench-coordination",
                                  argv=argv, operations=c["threads"]*c["ops"], timeout=180))
    random.Random(330900+repeat).shuffle(block)
    jobs.extend(block)

durable_cases = [
    dict(name="durable-pair-1", threads=1, ops=5000, reads=0),
    dict(name="durable-pair-4", threads=4, ops=30000, reads=0),
    dict(name="durable-mixed50-8", threads=8, ops=30000, reads=50),
]
for repeat in range(3):
    block = []
    for c in durable_cases:
        for phase in ["throughput", "latency"]:
            for backend in ["f8", "candidate"]:
                block.append(dict(panel="durable", case=c["name"], repeat=repeat, backend=backend,
                    phase=phase, binary="durable", argv=[backend, str(c["threads"]), str(c["ops"]),
                    "256", str(c["reads"]), phase, "{wal_parent}"],
                    operations=c["threads"]*c["ops"], timeout=300))
    random.Random(330990+repeat).shuffle(block)
    jobs.extend(block)

for i, job in enumerate(jobs):
    job["id"] = f"{i:03d}"
plan = dict(schema=1, compiler="rustc 1.100.0 (0ef1bc386 2026-11-09)",
    receiver="cb6b816923bd6f074599e7eda7afed3dea2df7d5", repeat_count=3,
    normal_cases=cases, durable_cases=durable_cases, jobs=jobs,
    expected_jobs=len(jobs), expected_operations=sum(j["operations"] for j in jobs),
    common_lock="/tmp/nazo-state-round5-timing.lock", retries=0)
out = HERE / "PLAN.json"
if out.exists():
    raise SystemExit("refuse to replace an existing plan")
out.write_text(json.dumps(plan, indent=2)+"\n")
print(json.dumps({"jobs":len(jobs),"operations":plan["expected_operations"],
                  "plan_sha256":hashlib.sha256(out.read_bytes()).hexdigest()}))
