"""Measure fresh processes on the same warmed, immutable main-generated WALs."""
import argparse
import csv
import os
from pathlib import Path
import random
import subprocess

CASES = ("adjacent", "interleave", "stream", "tiny", "wide", "barrier", "tx")
MODES = ("original", "aa", "window", "adjacent", "slots")

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("original")
    parser.add_argument("candidate")
    parser.add_argument("data", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--rounds", type=int, default=9)
    parser.add_argument("--modes", default=",".join(MODES))
    parser.add_argument("--cases", default=",".join(CASES))
    args = parser.parse_args()
    rng = random.Random(41325)
    args.data.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env.pop("NAZO_REPLAY_STUDY", None)
    for case in args.cases.split(","):
        path = args.data / case
        if not (path / "state.wal").exists():
            subprocess.run([args.original, "make", path, case], check=True, env=env)
    with args.output.open("w") as f:
        out = csv.writer(f, lineterminator="\n")
        out.writerow("round,case,mode,wal_bytes,open_ns,cpu_ns,hwm_kib,drop_ns,drop_cpu_ns,digest".split(","))
        digests = {}
        for round_id in range(args.rounds):
            cases = args.cases.split(",")
            rng.shuffle(cases)
            for case in cases:
                path = args.data / case
                modes = args.modes.split(",")
                rng.shuffle(modes)
                for mode in modes:
                    binary = args.original if mode == "original" else args.candidate
                    proc = subprocess.run([binary, "open", path, case], env={**env, "NAZO_REPLAY_STUDY":mode}, check=True, capture_output=True, text=True)
                    row = proc.stdout.strip().split(",")
                    if len(row) != 6 or digests.setdefault(case, row[-1]) != row[-1]:
                        raise RuntimeError((case, mode, row))
                    out.writerow([round_id, case, mode, (path / "state.wal").stat().st_size, *row])
                f.flush()

if __name__ == "__main__":
    main()
