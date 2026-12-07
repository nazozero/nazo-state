"""Run verified release examples with interleaved arms on one CPU; retain every window."""
import argparse
import csv
import os
from pathlib import Path
import random
import resource
import subprocess

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("dir", type=Path, help="directory containing A, V, D and VD executables")
    parser.add_argument("out", type=Path)
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    parser.add_argument("--arms", nargs="+", default=["A","AA","V","D","VD"])
    args = parser.parse_args()
    os.sched_setaffinity(0, {args.cpu})
    rng = random.Random(138)
    cases = [(op, n, shards, shape)
             for op in ("get", "miss", "cycle")
             for n in (1, 2, 8, 32)
             for shards in (1, 64)
             for shape in (("short","heap","long","ttl") if op != "miss" else ("short",))]
    with args.out.open("w", buffering=1) as out:
        w = csv.writer(out)
        w.writerow("round,op,keys,shards,shape,arm,count,wall_ns,p50_ns,p99_ns,p999_ns,samples,process_cpu_s".split(","))
        for r in range(1, 7):
            rng.shuffle(cases)
            for op,n,shards,shape in cases:
                arms = list(args.arms)
                rng.shuffle(arms)
                count = max(10000, 100000 // n)
                for arm in arms:
                    command = [str((args.dir / ("A" if arm == "AA" else arm)).resolve()),op,str(n),str(shards),shape,str(count)]
                    before = resource.getrusage(resource.RUSAGE_CHILDREN)
                    row = subprocess.check_output(command, text=True).strip().split(",")
                    after = resource.getrusage(resource.RUSAGE_CHILDREN)
                    w.writerow([r,op,n,shards,shape,arm,count,*row,after.ru_utime+after.ru_stime-before.ru_utime-before.ru_stime])
if __name__ == "__main__":
    main()
