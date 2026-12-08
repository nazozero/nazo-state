"""Run fresh, rotated Linux trials and write CSV on stdout."""
import argparse
import fcntl
import os
import subprocess
import sys

SEEDS = [1337, 47, 707, 9901, 31]
HEADER = ("seed,mode,shape,n,cap,phase,ops,wall_ns_op,cpu_ns_op,sample_p99_ns,"
          "build_pss_anon_delta_kib,key_bytes,key_capacity,page_count,checksum")
OUTLIER_HEADER = ("seed,mode,wall_ns,process_cpu_ns,pss_before_kib,pss_after_kib,"
                  "key_bytes_before,key_bytes_after,key_bytes_after_delete")


def rotated(items, turn):
    offset = turn % len(items)
    return items[offset:] + items[:offset]


def run_locked(commands):
    path = os.environ.get("NAZO_BENCH_LOCK", "/tmp/nazo-045df2-bench.lock")
    with open(path, "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        for command in commands:
            subprocess.run(command, stdout=sys.stdout, check=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("exe")
    p.add_argument("--suite", choices=["screen", "million", "quotient", "anchor-million",
                                       "drift", "outlier"], default="screen")
    p.add_argument("--rounds", type=int, default=3)
    p.add_argument("--cpu", type=int)
    args = p.parse_args()
    if args.cpu is not None:
        os.sched_setaffinity(0, {args.cpu})
    if args.suite == "outlier":
        print(OUTLIER_HEADER, flush=True)
        for r in range(args.rounds):
            modes = rotated(["plain", "factored", "cut", "q8", "main"], r)
            run_locked([[args.exe, m, "outlier", str(r)] for m in modes])
        return
    print(HEADER, flush=True)
    n = 1048576 if "million" in args.suite else 65536
    shapes = ["drift"] if args.suite == "drift" else ["tenant", "entropy", "short"]
    for r in range(args.rounds):
        seed = SEEDS[r % len(SEEDS)] + (r // len(SEEDS)) * 13
        for shape in shapes:
            modes = {
                "screen": ["plain", "factored", "hash"],
                "million": ["plain", "factored", "hash"],
                "quotient": ["hash", "q8", "q16"],
                "anchor-million": ["main", "q8"] if shape == "tenant" else ["main"],
                "drift": ["plain", "factored", "cut", "q8", "q16", "main"],
            }[args.suite]
            for mode in rotated(modes, r):
                run_locked([[args.exe, mode, shape, str(n), str(seed), "64"]])


if __name__ == "__main__":
    main()
