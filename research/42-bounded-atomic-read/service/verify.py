#!/usr/bin/env python3
"""Check complete round/arm/case/depth coverage and observed totals."""
from itertools import product
from collections import Counter
from pathlib import Path
import sys
from summarize import load

for name in sys.argv[1:]:
    directory = Path(name)
    timings = load(directory/"timed.jsonl")
    alloc = load(directory/"alloc.jsonl")
    assert timings[0]["binary_sha256"] == alloc[0]["binary_sha256"]
    cases = timings[0]["cases"]
    modes = timings[0]["modes"]
    arms = ("baseline","dynamic")
    records = [r for r in timings if r["record"] == "timed"]
    keys = ("round","mode","arm","case","depth")
    assert Counter(tuple(r[k] for k in keys) for r in records) == Counter(product(range(1,5),modes,arms,cases,(1,32)))
    assert all(r["server_cpu_ns"] > 0 and r["client_cpu_ns"] > 0 and r["elapsed_ns"] > 0 and r["ops"] == {1:12288,32:32768}[r["depth"]] for r in records)
    for r in records:
        if r["depth"] == 1:
            assert r["rtt_p50_ns"] <= r["rtt_p95_ns"] <= r["rtt_p99_ns"] <= r["rtt_p99.9_ns"] <= r["rtt_max_ns"]
    counters = [r for r in alloc if r["record"] == "allocator"]
    assert Counter(tuple(r[k] for k in keys[:-1]) for r in counters) == Counter(product(range(1,3),modes,arms,cases))
    assert all(r["ops"] == 3968 for r in counters)
    for kind in ("get_only_memory","final_memory"):
        assert Counter((r["round"],r["mode"],r["arm"]) for r in timings if r["record"] == kind) == Counter(product(range(1,5),modes,arms))
    total = sum(r["ops"] for r in records)
    diagnostic = sum(r["ops"] for r in counters)
    long_total = 0
    for longer in (directory/"long-small.jsonl", directory/"long-same.jsonl"):
        if not longer.exists():
            continue
        long_rows = load(longer)
        assert long_rows[0]["binary_sha256"] == timings[0]["binary_sha256"]
        records_long = long_rows[1:]
        assert Counter(tuple(r[k] for k in keys) for r in records_long) == Counter(product(range(1,7),modes,arms,long_rows[0]["case_order"],(32,)))
        assert all(r["ops"]==262144 for r in records_long)
        long_total += sum(r["ops"] for r in records_long)
    print(f"{directory}: {len(records)} timing rows / {total} replies, {len(counters)} alloc rows / {diagnostic} replies, {long_total} long-panel replies")
