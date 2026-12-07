"""Summarize independent baseline/candidate process pairs from run.py."""
import csv
import statistics
from collections import defaultdict
from pathlib import Path

root = Path(__file__).resolve().parent
for panel in ("final", "repeat", "controls"):
    groups = defaultdict(lambda: defaultdict(dict))
    for r in csv.DictReader((root / (panel + ".csv")).open()):
        key = r["mode"], int(r["key"]), int(r["value"])
        runs = groups[key][int(r["round"])]
        assert r["variant"] not in runs
        runs[r["variant"]] = r
    with (root / (panel + "-summary.csv")).open("w") as report:
        out = csv.writer(report)
        out.writerow("mode key value pairs base_ns candidate_ns time_ratio cpu_ratio p99_ratio p999_ratio pss_ratio faster_pairs".split())
        for (mode, key, value), g in sorted(groups.items()):
            assert all(set(pair) == {"base","candidate"} for pair in g.values())
            med = statistics.median
            def ratios(field):
                return [int(p["candidate"][field]) / int(p["base"][field]) for p in g.values()]
            ns = [med(int(p[v]["wall_ns"]) / int(p[v]["cycles"]) for p in g.values())
                  for v in ("base", "candidate")]
            out.writerow([mode, key, value, len(g), *[round(v, 2) for v in ns],
                          *[round(med(ratios(field)), 4)
                            for field in ("wall_ns", "cpu_ns", "p99_ns", "p999_ns", "pss_kib")],
                          sum(v < 1 for v in ratios("wall_ns"))])
