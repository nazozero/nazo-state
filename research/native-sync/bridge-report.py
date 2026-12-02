#!/usr/bin/env python3
"""Normalize fixed-work throughput to the preserved measured wall interval."""
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import statistics
import sys


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    data, output = map(Path, sys.argv[1:])
    plan_path = data / "plan.json"
    ledger = data / "rounds.jsonl"
    plan = json.loads(plan_path.read_text())
    rows = [json.loads(line) for line in ledger.read_text().splitlines()]
    assert [r["id"] for r in rows] == [r["id"] for r in plan["rows"]]
    groups = defaultdict(dict)
    for r in rows:
        assert r["status"] == "recorded"
        path = data / "raw" / r["id"] / "stdout.json"
        assert sha(path) == r["raw_sha256"]
        main = json.loads(path.read_text())["result"]["measurement"]
        n, elapsed = main["operations"], main["process_cpu_wall_window_ns"]
        assert n == 4096
        assert elapsed > 0
        r["metrics"]["legacy_nominal_floor_ops_s"] = r["metrics"]["throughput"]
        r["metrics"]["throughput"] = n * 1e9 / elapsed
        r["window_ns"] = elapsed
        if r["diagnostic"]:
            d = r["counts"]
            d["sync_per_op"] = d["sync"] / n
            d["sync_mean_us"] = d["sync_ns_sum"] / d["sync"] / 1000
            d["sync_mean_inflight"] = d["sync_ns_sum"] / elapsed
        groups[r["pass_name"],r["diagnostic"],r["rep"]][r["stores"]] = r

    metrics = defaultdict(list)
    for (phase, diagnostic, rep), g in groups.items():
        standard = ["throughput","cpu_ns_per_op","rss_kib","pss_kib"] if phase == "throughput" else ["p95_ns","p99_ns"]
        if diagnostic:
            keys=("sync_per_op","sync_mean_us","sync_mean_inflight","sync_fd_distinct","sync_peak","write","bytes")
            for k in keys:
                for n in (1,4):
                    metrics[f"diagnostic-{n}",k].append(g[n]["counts"][k])
            continue
        fields = {k:{n:g[n]["metrics"][k] for n in (1,4)} for k in standard}
        if phase == "throughput":
            for k in ("reopen_ns","reopen_cpu_ns","checkpoint_ns","checkpoint_cpu_ns","wal_bytes",
                      "checkpoint_bytes","lifecycle_wall_ns","lifecycle_cpu_ns"):
                fields[k] = {n:g[n][k] for n in (1,4)}
        for k,d in fields.items():
            for n in (1,4):
                metrics[str(n),k].append(d[n])
            metrics["4÷1",k].append(d[4] / d[1])

    table = defaultdict(dict)
    for (k,m), values in metrics.items():
        table[k][m] = dict(median=statistics.median(values),low=min(values),high=max(values),rounds=values)
    output.mkdir(exist_ok=False)
    compact = {k:v for k,v in plan.items() if k!="rows"}
    compact.update(completed=len(rows), plan_sha256=sha(plan_path), raw_ledger_sha256=sha(ledger),
                   throughput_denominator="process CPU wall window actually measured")
    (output/"bridge-summary.json").write_text(json.dumps(
        dict(receipt=compact, values=table), indent=2, ensure_ascii=False)+"\n", encoding="utf-8")
    (output/"bridge-rounds.jsonl").write_text(
        "".join(json.dumps(x,separators=(",",":"))+"\n" for x in rows), encoding="utf-8")


if __name__ == "__main__":
    main()
