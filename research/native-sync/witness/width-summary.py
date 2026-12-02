"""Reduce the width-only, three-arm experiment; print one row per paired metric."""
import csv
import gzip
import json
import sys
from pathlib import Path
from statistics import median

source = Path(sys.argv[1])
open_file = gzip.open if source.suffix == ".gz" else open
with open_file(source, "rt") as stream:
    rows = [json.loads(line) for line in stream]
index = {(r["cell"], r["rep"], r["phase"], r["arm"]): r for r in rows}
assert len(rows) == len(index) == 72
assert all(r["oracle"]["recovered_full_payload_keys"] == 512 for r in rows)

metrics = [
    ("throughput", ("ops_s",)),
    ("throughput", ("cpu_ns_op",)),
    ("throughput", ("rss_pss", "rss_kib")),
    ("throughput", ("rss_pss", "pss_kib")),
    ("throughput", ("full_wall_ns",)),
    ("throughput", ("full_cpu_ns",)),
]
for role in ("write", "read"):
    for percentile in ("p95_ns", "p99_ns", "p999_ns"):
        metrics.append(("latency", ("role", role, percentile)))

def value(row, path):
    for key in path:
        row = row[key]
    return row

out = csv.writer(sys.stdout, lineterminator="\n")
out.writerow(("cell", "arm", "reference", "metric", "arm_median", "ref_median",
              "paired_ratio", "min_ratio", "max_ratio", "wins", "pairs"))
for cell in ("w8", "w4", "m8", "w1s"):
    for arm, reference in (("eight", "four"), ("eight", "kevy"), ("four", "kevy")):
        for phase, path in metrics:
            a = [value(index[cell, rep, phase, arm], path) for rep in range(3)]
            b = [value(index[cell, rep, phase, reference], path) for rep in range(3)]
            if None in a or None in b:
                continue
            ratios = [x / y for x, y in zip(a, b)]
            wins = sum(x > 1 if path == ("ops_s",) else x < 1 for x in ratios)
            out.writerow((cell, arm, reference, ".".join(path), median(a), median(b),
                          median(ratios), min(ratios), max(ratios), wins, len(ratios)))
