"""Time a verified hot-cache reopen against release directories built with fixed-clock."""
import argparse
import csv
import hashlib
import itertools
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "persistence"))
from compile_bench import build


def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("main", "prior", "candidate", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    cpu = min(os.sched_getaffinity(0))
    with tempfile.TemporaryDirectory() as scratch:
        work = Path(scratch)
        arms = ["main", "prior", "candidate"]
        for arm in arms:
            build(HERE / "reopen.rs", work / arm, getattr(args, arm).resolve(), arm == "main")
        meta = dict(rustc=subprocess.check_output(["rustc", "-Vv"], text=True), cpu=cpu,
                    binaries={a: sha(work / a) for a in arms}, wals={})
        cases = [
            ("singleton", 65536, 65536, 8, 1), ("transaction", 65536, 65536, 8, 32),
            ("overwrite", 4096, 32, 16384, 1), ("independent", 4096, 4096, 16384, 1),
            ("long-value", 256, 256, 131072, 1), ("large-frame", 4096, 4096, 4096, 64),
        ]
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open("w") as output:
            log = csv.writer(output, lineterminator="\n")
            log.writerow("case round mode arm n keys width batch elapsed_ns cpu_ns hwm_kib pss_kib".split())
            for case, n, keys, width, batch in cases:
                with tempfile.TemporaryDirectory(dir=work) as d:
                    inputs = [str(v) for v in (d, n, keys, width, batch)]
                    subprocess.run([work / "main", "seed", *inputs], check=True)
                    wal = Path(d) / "state.wal"
                    meta["wals"][case] = sha(wal)
                    for r, order in enumerate(itertools.permutations(arms), 1):
                        for mode in ("write", "sync"):
                            for arm in order:
                                raw = subprocess.check_output(
                                    ["taskset", "-c", str(cpu), work / arm, mode, *inputs], text=True)
                                log.writerow([case, r, mode, arm, n, keys, width, batch, *raw.strip().split(",")])
                            output.flush()
                    assert sha(wal) == meta["wals"][case]
        args.output.with_suffix(".json").write_text(json.dumps(meta, indent=2) + "\n")


if __name__ == "__main__":
    main()
