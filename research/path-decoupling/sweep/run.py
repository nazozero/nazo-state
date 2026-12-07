"""Linux. Arguments are baseline and candidate bench binaries, output CSV, writer and reader CPU."""
import csv
import itertools
import subprocess
import sys

a, b, destination, writer, reader = sys.argv[1:]
cases = [
    ("renew", 131072, 1), ("cancel", 131072, 1), ("due", 131072, 1),
    ("dense", 131072, 1), ("renew", 1000000, 1), ("renew", 131072, 256),
    ("edge-renew", 131072, 1), ("edge-due", 131072, 1), ("reader", 131072, 1),
]
with open(destination, "x", newline="") as out:
    rows = csv.writer(out)
    rows.writerow("round arm case rows shards sweeps sweep_p50_ns sweep_p99_ns writer_cpu_per_cycle_ns examined removed reads read_scheduled_p99_ns read_scheduled_p999_ns read_service_p99_ns pss_kib".split())
    for r in range(6):
        for case in cases:
            # AA uses the exact baseline file. Rotate all six orderings.
            for label in list(itertools.permutations(("A", "AA", "B")))[r]:
                cmd = [b if label == "B" else a, *map(str, case), writer, reader]
                line = subprocess.check_output(cmd, text=True).strip()
                rows.writerow([r, label, *line.split(",")])
                out.flush()
