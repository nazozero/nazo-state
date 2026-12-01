#!/usr/bin/env python3
"""Balanced treatment order. Each process reuses its own four-shard resident store."""
import argparse
import json
import os
import subprocess
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument("binary", type=Path)
p.add_argument("output", type=Path)
p.add_argument("--cpus", default="2,3,4,5")
p.add_argument("--rounds", type=int, default=6)
p.add_argument("--calls-per-lane", type=int, default=262144)
p.add_argument("--open-calls-per-lane", type=int, default=131072)
p.add_argument("--open-rounds", type=int, default=3)
p.add_argument("--rates", default="1000000,4000000,12000000")
a = p.parse_args()
a.output.mkdir(parents=True, exist_ok=True)
cases = [f"{place}-{layout}" for place in ["four", "one"] for layout in ["owned", "private", "shared"]]
williams = [0, 1, 5, 2, 4, 3]

def execute(engine, mode, rep, n, rate=0):
    order = [cases[(i + rep) % 6] for i in williams]
    seed = 408 + rep
    cmd = [str(a.binary.resolve()), engine, a.cpus, str(n), str(seed), mode, str(rate), ",".join(order)]
    name = f"{mode}-{rep}-{engine}-{rate}.jsonl"
    out = a.output / name
    if not out.exists():
        result = subprocess.run(cmd, check=True, capture_output=True, text=True, timeout=600)
        rows = [json.loads(line) for line in result.stdout.splitlines()]
        assert [r["case"] for r in rows] == order and all(r["calls"] == 4 * n for r in rows)
        assert all(r["per_key_final"] == n // 4 for r in rows)
        out.with_suffix(".tmp").write_text(result.stdout)
        os.replace(out.with_suffix(".tmp"), out)
        with (a.output / "commands.jsonl").open("a") as f:
            print(json.dumps({"artifact": name, "argv": cmd}), file=f)
        print(name, flush=True)

for engine in ["nazo","kevy"]:
    execute(engine, "audit", 0, 32768)
for rep in range(a.rounds):
    engines = ["nazo", "kevy"] if rep % 2 == 0 else ["kevy", "nazo"]
    modes = ["plain","samples"] if rep % 2 == 0 else ["samples", "plain"]
    for mode in modes:
        for engine in engines:
            execute(engine, mode, rep, a.calls_per_lane)
rates = list(map(int, a.rates.split(",")))
for rep in range(a.open_rounds):
    engines = ["nazo","kevy"] if rep%2==0 else ["kevy","nazo"]
    for rate in rates[rep % len(rates):] + rates[:rep % len(rates)]:
        for engine in engines:
            execute(engine, "open", rep, a.open_calls_per_lane, rate)
