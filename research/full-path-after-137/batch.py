"""Interleave verified release examples on one CPU and retain every timing window."""
import argparse
import csv
import os
from pathlib import Path
import random
import resource
import subprocess


def child_cpu():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return usage.ru_utime + usage.ru_stime


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dir", type=Path, help="directory containing the named release binaries")
    parser.add_argument("out", type=Path)
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    parser.add_argument("--arms", nargs="+", default=["A", "AA", "V", "D", "VD"])
    args = parser.parse_args()
    os.sched_setaffinity(0, {args.cpu})
    rng = random.Random(138)
    cases = [
        (op, n, shards, shape)
        for op in ("get", "miss", "cycle")
        for n in (1, 2, 8, 32)
        for shards in (1, 64)
        for shape in (("short",) if op == "miss" else ("short", "heap", "long", "ttl"))
    ]
    with args.out.open("w", buffering=1) as out:
        writer = csv.writer(out)
        writer.writerow(("round", "op", "keys", "shards", "shape", "arm", "count",
                         "wall_ns", "p50_ns", "p99_ns", "p999_ns", "samples", "process_cpu_s"))
        for rnd in range(1, 7):
            rng.shuffle(cases)
            for op, n, shards, shape in cases:
                arms = list(args.arms)
                rng.shuffle(arms)
                count = max(10000, 100000 // n)
                for arm in arms:
                    binary = args.dir / ("A" if arm == "AA" else arm)
                    command = [binary.resolve(), op, str(n), str(shards), shape, str(count)]
                    before = child_cpu()
                    timing = subprocess.check_output(command, text=True).strip().split(",")
                    writer.writerow([rnd, op, n, shards, shape, arm, count, *timing, child_cpu() - before])


if __name__ == "__main__":
    main()
