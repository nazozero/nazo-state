"""Alternate two build-matched binaries on one pinned CPU, one process per cell."""
import argparse
import csv
import random
import subprocess
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("baseline")
parser.add_argument("candidate")
parser.add_argument("output", type=Path)
parser.add_argument("--rounds", type=int, default=6)
parser.add_argument("--cpu", default="5")
parser.add_argument("--repeat", action="store_true", help="run the longer control panel")
args = parser.parse_args()
workloads = [
    (mode, key, size)
    for mode in ["cycle", "borrow", "fresh", "tail", "excess"]
    for key in [16, 17, 48]
    for size in [64, 4096, 524288]
    if (mode == "cycle" or key == 17 or (mode == "fresh" and size == 64))
]
if args.repeat:
    workloads = [("borrow", 17, 4096), ("fresh", 17, 4096),
                 ("cycle", 16, 4096), ("cycle", 17, 524288), ("fresh", 17, 524288)]
with args.output.open("w", newline="") as f:
    writer = csv.writer(f)
    writer.writerow("round variant mode key value cycles wall_ns cpu_ns samples p50_ns p99_ns p999_ns pss_kib fresh_input_pointer_retained".split())
    for round_index in range(8 if args.repeat else args.rounds):
        if not args.repeat:
            random.Random(107 + round_index).shuffle(workloads)
        for case, (mode, key, size) in enumerate(workloads):
            builds = [("base", args.baseline), ("candidate", args.candidate)]
            if args.repeat and case == 3 and round_index >= 2:
                continue
            ordering = case if args.repeat else (key + size) % 7 + len(mode)
            if (round_index + ordering) % 2:
                builds.reverse()
            count = {64: 300000, 4096: 120000, 524288: 5500}[size]
            if args.repeat:
                count = [1500000, 1000000, 2000000, 300000, 12000][case]
            for label, path in builds:
                result = subprocess.check_output([
                    "taskset", "-c", args.cpu, path, mode, str(key), str(size), str(count)
                ], text=True)
                writer.writerow([round_index + 1, label] + result.strip().split(","))
                f.flush()
