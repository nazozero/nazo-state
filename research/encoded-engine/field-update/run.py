"""Run independent field and generic two-key panels. Requires Linux and release rlibs.
python run.py MAIN_RLIB PR133_PREVIOUS_RLIB CANDIDATE_RLIB RESULTS_DIR DATA_DIR --cpu 0
"""
import argparse
import csv
import hashlib
from itertools import permutations
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

here = Path(__file__).resolve().parent
sys.path.insert(0, str(here.parent / "persistence"))
from compile_bench import build


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("native", "previous", "candidate", "results", "data"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--rounds", type=int, default=6)
    parser.add_argument("--cpu", type=int)
    args = parser.parse_args()
    for path in (args.native, args.previous, args.candidate):
        if not path.is_file():
            parser.error("pass exact release rlib files")
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    if args.cpu is not None:
        os.sched_setaffinity(0, {args.cpu})
    args.data.mkdir(parents=True, exist_ok=True)
    args.results.mkdir(parents=True, exist_ok=True)
    field_source = here / "bench.rs"
    tx_source = here.parent / "embedded.rs"
    libs = {name: getattr(args, name).resolve() for name in ("native", "previous", "candidate")}
    with tempfile.TemporaryDirectory(dir=args.results) as temp:
        work = Path(temp)
        binaries = {}
        for name, lib in libs.items():
            for panel, source in (("tx", tx_source), ("field", field_source)):
                if panel == "field" and name == "previous":
                    continue
                binary = work / (panel + "-" + name)
                build(source, binary, lib, name == "native")
                binaries[panel, name] = binary
        metadata = {
            "rustc": subprocess.check_output(["rustc", "-Vv"], text=True),
            "kernel": tuple(os.uname()),
            "affinity": sorted(os.sched_getaffinity(0)),
            "filesystem": subprocess.check_output(["findmnt", "-T", args.data, "-no", "SOURCE,FSTYPE,OPTIONS"], text=True).strip(),
            "rlib_sha256": {name: digest(lib) for name, lib in libs.items()},
            "binary_sha256": {str(k): digest(b) for k, b in binaries.items()},
            "source_sha256": {p.name: digest(p) for p in (field_source, tx_source)},
        }
        (args.results / "identity.json").write_text(json.dumps(metadata, indent=2) + "\n")
        with (args.results / "fields.csv").open("w", newline="") as fields, (args.results / "tx.csv").open("w", newline="") as tx:
            fw, tw = csv.writer(fields), csv.writer(tx)
            fw.writerow(("round", "mode", "arm", "logical_bytes", "count", "wall_ns", "cpu_ns", "samples", "p95_ns", "p99_ns", "p999_ns", "directory_entry_bytes", "reopen_ns"))
            tw.writerow(("round", "arm", "phase", "count", "wall_ns", "pss_kib", "p95_ns", "p99_ns", "p999_ns", "cpu_ns", "samples"))
            for r in range(args.rounds):
                for mode in ("memory", "write", "sync"):
                    order = ("native", "whole", "field") if mode == "memory" else ("whole", "field")
                    orders = list(permutations(order))
                    for size, mem_count, durable_count in ((32, 262144, 2048), (4096, 131072, 1024), (524288, 8192, 128)):
                        for arm in orders[r % len(orders)]:
                            count = mem_count if mode == "memory" else durable_count
                            binary = binaries["field", "native" if arm == "native" else "candidate"]
                            with tempfile.TemporaryDirectory(dir=args.data) as db:
                                output = subprocess.check_output([binary, mode, arm, str(size), str(count), db], text=True)
                            fw.writerow((r + 1, mode, arm, size, *next(csv.reader([output]))))
                            fields.flush()
                for arm in list(permutations(libs))[r % 6]:
                    output = subprocess.check_output([binaries["tx", arm], "tx2", "524288"], text=True)
                    tw.writerow((r + 1, arm, *next(csv.reader([output]))))
                    tx.flush()


if __name__ == "__main__":
    main()
