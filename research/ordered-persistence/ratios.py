"""Derive the paired TCP ratios from bench.py CSV (all arms sharing a cell)."""

import argparse
import csv
from pathlib import Path
from statistics import median

METRICS = (
    "qps",
    "batch_p99_us",
    "server_cpu_us_op",
    "pss_before_kib",
    "pss_after_kib",
    "peak_rss_kib",
)


def load(path):
    cells = {}
    with path.open() as file:
        for row in csv.DictReader(file):
            cell = tuple(
                row[key] for key in ("mode", "op", "clients", "depth", "batches")
            )
            sample = (row["arm"], int(row["round"]))
            group = cells.setdefault(cell, {})
            if sample in group:
                raise ValueError(f"duplicate {sample} in {cell}")
            group[sample] = row
    return cells


def compare(samples, numerator, denominator):
    rounds = {r for arm, r in samples if arm == numerator}
    if not rounds or rounds != {r for arm, r in samples if arm == denominator}:
        raise ValueError(f"missing round for {numerator} or {denominator}")
    pairs = [(samples[numerator, r], samples[denominator, r]) for r in sorted(rounds)]
    ratios = [median(float(a[m]) / float(b[m]) for a, b in pairs) for m in METRICS]
    peak_delta = median(
        float(a["peak_rss_kib"]) - float(b["peak_rss_kib"]) for a, b in pairs
    )
    pss_delta = median(
        float(a["pss_after_kib"]) - float(b["pss_after_kib"]) for a, b in pairs
    )
    return [len(rounds), *ratios, pss_delta, peak_delta]


if __name__ == "__main__":
    import sys

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("file", type=Path)
    parser.add_argument("numerator")
    parser.add_argument("denominator")
    args = parser.parse_args()
    writer = csv.writer(sys.stdout)
    writer.writerow(
        [
            "mode",
            "op",
            "clients",
            "depth",
            "batches",
            "pairs",
            *[m + "_ratio" for m in METRICS],
            "pss_after_difference_kib",
            "peak_rss_difference_kib",
        ]
    )
    for cell, samples in load(args.file).items():
        writer.writerow([*cell, *compare(samples, args.numerator, args.denominator)])
