"""Four pre-scheduled embedded clients, validating that every arrival completes."""
import argparse
import csv
import itertools
from pathlib import Path
import subprocess
import sys

p = argparse.ArgumentParser()
p.add_argument("bin_dir", type=Path)
p.add_argument("--engines", nargs="+", default=["base", "owned", "extent"])
args = p.parse_args()
writer = csv.writer(sys.stdout)
writer.writerow(("round engine offered_ops_s workers scheduled completed offer_window_ns elapsed_ns "
                 "achieved_ops_s late_drain_ns completed_after_window service_p99_ns service_p999_ns "
                 "response_p99_ns response_p999_ns start_lateness_p99_ns start_lateness_p999_ns").split())
for run, order in enumerate(itertools.permutations(args.engines), 1):
    for case in ("offered500", "offered2000"):
        for engine in order:
            result = subprocess.run([args.bin_dir / engine, case, "."], text=True, capture_output=True, check=True)
            fields = next(csv.reader([result.stdout.strip()]))
            assert len(fields) == 15 and fields[2] == fields[3]
            writer.writerow([run, engine, *fields])
    sys.stdout.flush()
