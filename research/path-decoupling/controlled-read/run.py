"""Counterbalanced same-binary and baseline/candidate pairs, including all events."""
import argparse
import csv
import hashlib
import json
import subprocess
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--base", type=Path, required=True)
parser.add_argument("--candidate", type=Path, required=True)
parser.add_argument("--out", type=Path, required=True)
args = parser.parse_args()
def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
arms = {"a1": args.base.resolve(), "a2": args.base.resolve(),
        "baseline": args.base.resolve(), "candidate": args.candidate.resolve()}
args.out.mkdir(exist_ok=True, parents=True)
(args.out / "identity.json").write_text(json.dumps({arm: sha(exe) for arm, exe in arms.items()}, indent=2))
runs = 6
count = 128
with (args.out / "samples.csv").open("x", newline="") as f:
    writer = csv.writer(f)
    writer.writerow(["mode","round","arm","position","sample","plan_ns","read_plan_ns","enter_ns",
                     "exit_ns","issued_ns","returned_ns","examined"])
    for rnd in range(runs):
        for ix, mode in enumerate((["sweep","idle"] if rnd % 2 == 0 else ["idle","sweep"])):
            seq = (["baseline","candidate","a1","a2"] if (rnd//2 + ix) % 2 == 0
                   else ["a1","a2","baseline","candidate"])
            if rnd % 2 == 1:
                seq = list(reversed(seq))
            for pos, arm in enumerate(seq):
                proc = subprocess.run([str(arms[arm]), mode, str(count)], check=True, capture_output=True,
                                      text=True, timeout=90)
                samples = list(csv.reader(proc.stdout.splitlines()))
                assert len(samples) == count
                for row in samples:
                    assert len(row) == 8
                    writer.writerow([mode, rnd+1, arm, pos, *row])
            f.flush()
            print(rnd+1, mode, flush=True)
