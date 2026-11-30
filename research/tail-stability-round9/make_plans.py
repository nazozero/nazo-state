#!/usr/bin/env python3
"""Generate the U9 finite plans before timing; never choose repeats from results."""
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parent
OLD = "d97179f6e91dece403cab8a4dd0498abdec0f0fb"


def save(name, rows):
    assert len({r["run_id"] for r in rows}) == len(rows)
    (ROOT / "results" / (name + "-plan.json")).write_text(json.dumps(rows, indent=2) + "\n")
    print(name, len(rows), sum(r["rate"] * r["duration_ms"] // 1000 for r in rows))


base = dict(variant="parent", work="mixed20", keys=8192, shards=256, workers=4,
            rate=15000, duration_ms=10000, warmup_ms=1000, value_bytes=64,
            spin_ns=0, checkpoint_ms=0, maintenance_ms=0)
engines = ["noop", "nazo", "kevy", "redis", "valkey"]
memory = []
for repeat in range(3):
    for engine in engines[repeat:] + engines[:repeat]:
        memory.append(dict(base, engine=engine, repeat=repeat,
                           run_id=f"u9-memory-{engine}-r{repeat}"))
save("memory", memory)

trace = []
engines = ["noop", "nazo", "kevy"]
for repeat in range(3):
    for engine in engines[repeat:] + engines[:repeat]:
        trace.append(dict(base, engine=engine, repeat=repeat, trace_file="auto",
                          trace_cpu=1, run_id=f"u9-trace-{engine}-r{repeat}",
                          note="Diagnostic intervention; per-call thread clocks are not performance evidence."))
save("trace", trace)

transactions = []
for repeat in range(3):
    for hot in (0, 99):
        for work in (("mixed20", "tx20") if repeat % 2 == 0 else ("tx20", "mixed20")):
            transactions.append(dict(base, engine="nazo", work=work, hot_percent=hot,
                                      repeat=repeat, run_id=f"u9-{work}-hot{hot}-r{repeat}",
                                      note="tx20 has two-key writes; mixed20 has one-key writes. This is a mechanism intervention, not equal logical work."))
save("transactions", transactions)

checkpoint = json.loads(subprocess.check_output([
    "git", "show", f"{OLD}:research/tail-stability/results/checkpoint-plan.json"
], cwd=ROOT).decode())
for row in checkpoint:
    row["run_id"] = "u9-" + row["run_id"]
    row["source_identity"] = {"parent": "F8 cb6b816923bd6f074599e7eda7afed3dea2df7d5",
                              "candidate": "U9 release shard guards after journal ownership; see build receipt",
                              "plan_origin": OLD}
save("checkpoint", checkpoint)

durability = json.loads((ROOT / "results" / "durability-plan.json").read_text())
for row in durability:
    row["variant"] = "parent"
save("durability", durability)
