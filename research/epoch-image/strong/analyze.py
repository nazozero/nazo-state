"""Recalculate absolute metrics and same-round ratios from the raw process records."""
import json, statistics, sys
from pathlib import Path

path = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).with_name("rows.jsonl")
rows = [json.loads(line) for line in path.read_text().splitlines()]
assert len(rows) == 144 and len({(e["round"], e["arm"], e["result"]["mode"], e["result"]["callers"],
                                   e["result"]["bytes"], e["result"]["pass"]) for e in rows}) == 144
print("| Mode | Writers | Value B | Arm | op/s | CPU µs/op | P95 µs | P99 µs | P99.9 µs | RSS / PSS KiB | Verified reopen ms |")
print("|---|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|")
for mode in ["write","sync"]:
    for callers in [1,4]:
        for size in [64,4096]:
            for arm in ["base","gather","strong"]:
                selected = [e["result"] for e in rows if e["arm"] == arm and
                            (e["result"]["mode"],e["result"]["callers"],e["result"]["bytes"]) == (mode,callers,size)]
                untimed = [r for r in selected if r["pass"] == "throughput"]
                timed = [r for r in selected if r["pass"] == "latency"]
                med=statistics.median
                ops=med(r["ops"]*1e9/r["elapsed_ns"] for r in untimed)
                cpu=med(r["cpu_ns"]/r["ops"]/1e3 for r in untimed)
                p95,p99,p999=[med(r[k]/1e3 for r in timed) for k in ["p95_ns","p99_ns","p999_ns"]]
                rss,pss=[med(r[k] for r in untimed) for k in ["rss_kib","pss_kib"]]
                reopen=med(r["reopen_ns"]/1e6 for r in untimed)
                print(f"| {mode} | {callers} | {size} | {arm} | {ops:,.0f} | {cpu:.3f} |"
                      f" {p95:.2f} | {p99:.2f} | {p999:.2f} | {rss} / {pss} | {reopen:.2f} |")
