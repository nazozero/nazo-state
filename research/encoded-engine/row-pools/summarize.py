"""Paired, per-round phase medians. Missing scheduler samples stay empty."""
import csv
from collections import defaultdict
from pathlib import Path
from statistics import median
import sys

source = Path(sys.argv[1])
arms = ("main", "current", "pool20", "pool24")
groups = defaultdict(dict)
with source.open() as stream:
    for row in csv.DictReader(stream):
        groups[row["case"], row["phase"]].setdefault(row["arm"], {})[row["round"]] = row

with Path(sys.argv[2]).open("w", newline="") as target:
    out = csv.writer(target, lineterminator="\n")
    out.writerow(["case", "phase", "arm", "pairs", "wall_vs_current", "cpu_vs_current",
                  "usable_cpu_pairs", "median_pss_kib", "pss_vs_current", "wall_vs_main"])
    for (case, phase), by_arm in groups.items():
        for arm in arms:
            rows = by_arm[arm]
            def ratio(field, ref):
                result = []
                for rnd, r in rows.items():
                    a, b = int(r[field]), int(by_arm[ref][rnd][field])
                    if a and b:
                        result.append(a / b)
                return len(result), round(median(result), 4) if result else ""
            cpu_count, cpu = ratio("cpu_ns", "current")
            out.writerow([case, phase, arm, len(rows), ratio("wall_ns", "current")[1],
                          cpu, cpu_count, median(int(r["pss_kib"]) for r in rows.values()),
                          ratio("pss_kib", "current")[1], ratio("wall_ns", "main")[1]])
