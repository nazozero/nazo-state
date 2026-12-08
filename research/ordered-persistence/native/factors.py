"""Independent one-call packing and natural commit gathering comparisons."""

import argparse
import csv
import os
from pathlib import Path
import resource
import subprocess
import tempfile


def cpu():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return usage.ru_utime + usage.ru_stime


def measure(args, arm, width, calls, n):
    env = dict(os.environ, CALLERS=str(calls))
    if args.panel == "pack-all":
        env["SINGLE_INLINE"] = "1"
    with tempfile.TemporaryDirectory(dir=args.root) as directory:
        cmd = [
            "taskset",
            "-c",
            args.cpu if calls == 1 else args.cpus,
            getattr(args, arm),
            directory,
            str(width),
            str(n),
        ]
        start = cpu()
        row = subprocess.check_output(cmd, env=env, text=True)
        process_us = (cpu() - start) * 1e6 / n
        rate, p99_ns = map(float, row.split(","))
        return rate, p99_ns / 1000, process_us


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("panel", choices=["pack-all", "pack-small", "natural"])
    ap.add_argument("base")
    ap.add_argument("trial")
    ap.add_argument("root")
    ap.add_argument("output", type=Path)
    assignment = sorted(os.sched_getaffinity(0))
    ap.add_argument("--cpu", default=str(assignment[-1]))
    ap.add_argument("--cpus", default=",".join(map(str, assignment[-4:])))
    args = ap.parse_args()
    small = args.panel == "pack-small"
    with args.output.open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(
            [
                "callers" if small else "width",
                "pair",
                "arm",
                "ops_s",
                "p99_us",
                "process_cpu_us_op",
            ]
        )
        for index in range(8 if small else 6):
            values = [1, 4] if small else [64, 16384]
            arms = ["base", "trial"]
            if index % 2:
                values.reverse()
                arms.reverse()
            for value in values:
                calls = value if small else 1 if args.panel == "pack-all" else 4
                width = 64 if small else value
                for arm in arms:
                    n = 512 if args.panel == "pack-all" else 1024
                    writer.writerow(
                        [value, index, arm, *measure(args, arm, width, calls, n)]
                    )
                    f.flush()


if __name__ == "__main__":
    main()
