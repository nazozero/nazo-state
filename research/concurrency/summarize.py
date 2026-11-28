#!/usr/bin/env python3
"""Validate and summarize retained aggregate rows using the standard library."""
import argparse
import csv
import itertools
import json
import math
from pathlib import Path
import statistics


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    env = json.loads((args.directory / "environment.json").read_text())
    rows = list(csv.DictReader((args.directory / "runs.csv").open()))
    expected = set(itertools.product(range(env["repetitions"]), env["backends"],
                                     env["scenarios"], env["threads"]))
    actual = {(int(r["repetition"]), r["backend"], r["scenario"], int(r["threads"])) for r in rows}
    assert actual == expected and len(rows) == len(expected), "missing/duplicate run"
    groups = {}
    for row in rows:
        operations, writes = int(row["operations"]), int(row["writes"])
        seconds, throughput = float(row["seconds"]), float(row["ops_per_second"])
        assert 0 <= writes <= operations
        assert seconds >= env["milliseconds"] / 1000
        assert math.isclose(throughput, operations / seconds, rel_tol=1e-8, abs_tol=0.001)
        assert int(row["sample_count"]) == int(row["read_sample_count"]) + int(row["write_sample_count"])
        groups.setdefault((int(row["threads"]), row["scenario"], row["backend"]), []).append(row)
    print(f"Validated {len(rows)} runs at `{env['research_commit']}`.\n")
    print("Throughput: Mops/s, median [minimum, maximum]; ranges are not confidence intervals.\n")
    for threads in env["threads"]:
        print(f"## {threads} workers\n")
        print("| Scenario | " + " | ".join(env["backends"]) + " |")
        print("|---|" + "---:|" * len(env["backends"]))
        for scene in env["scenarios"]:
            cells = []
            for backend in env["backends"]:
                rates = [float(r["ops_per_second"]) / 1e6 for r in groups[threads, scene, backend]]
                cells.append(f"{statistics.median(rates):.3f} [{min(rates):.3f}, {max(rates):.3f}]")
            print("| " + scene + " | " + " | ".join(cells) + " |")
        print()
    print("## Whole-process occupancy and sampled-write support\n")
    print("CPU includes warmup/startup/sorting; sample counts must qualify write p99.\n")
    print("| Workers | Scenario | Backend | CPU occupancy median | Worker max/min median | Write samples min–max | Sampled write p99 median (ns) |")
    print("|---:|---|---|---:|---:|---:|---:|")
    for (threads, scene, backend), group in sorted(groups.items()):
        cpu = [(float(r["process_user_s"]) + float(r["process_system_s"])) / float(r["process_wall_s"]) for r in group]
        imbalance = [int(r["max_worker_ops"]) / int(r["min_worker_ops"]) for r in group]
        counts = [int(r["write_sample_count"]) for r in group]
        tails = [float(r["write_p99_ns"]) for r in group if r["write_p99_ns"]]
        tail = f"{statistics.median(tails):.0f}" if tails else "—"
        print(f"| {threads} | {scene} | {backend} | {statistics.median(cpu):.2f} | {statistics.median(imbalance):.2f} | {min(counts)}–{max(counts)} | {tail} |")


if __name__ == "__main__":
    main()
