"""Run independent processes interleaved on one CPU. Each process checks its state."""
import csv
import os
import pathlib
import statistics
import subprocess
import sys

a, b, dest = sys.argv[1:]
cpu = min(os.sched_getaffinity(0))
arms = {"A": a, "B": b}
cases = [
    ("single", 131072, 384, 1), ("renew", 131072, 384, 1),
    ("directory", 131072, 384, 1), ("stale", 131072, 256, 1),
    ("burst", 131072, 256, 1), ("dense", 65536, 128, 1),
    ("burst", 1048576, 384, 64), ("directory", 1048576, 384, 64),
    ("read", 1048576, 131072, 64), ("read-ttl", 1048576, 131072, 64),
    ("renew-future", 131072, 65536, 64),
]
header = "round arm mode rows rounds shards wall_ns cpu_ns p99_ns examined removed pss_kib".split()
with open(dest, "w", newline="") as out:
    writer = csv.writer(out)
    writer.writerow(header)
    for mode, rows, rounds, shards in cases:
        pairs = []
        for r in range(6):
            pair = {}
            for arm in ("AB" if r % 2 == 0 else "BA"):
                command = ["taskset", "-c", str(cpu), arms[arm], mode, *map(str, (rows, rounds, shards))]
                values = subprocess.check_output(command, text=True).strip().split(",")
                writer.writerow([r, arm, *values])
                out.flush()
                pair[arm] = list(map(int, values[4:]))
            pairs.append(pair)
        def med(arm, col):
            return statistics.median(p[arm][col] for p in pairs)
        def ratio(col):
            return statistics.median(p["B"][col] / p["A"][col] for p in pairs)
        print(f"{mode} {rows=} {shards=} examined {med('A',3):g}->{med('B',3):g}, "
              f"wall {ratio(0):.3f}x, CPU {ratio(1):.3f}x, P99 {ratio(2):.3f}x, "
              f"PSS {med('A',5):g}->{med('B',5):g} KiB", flush=True)
