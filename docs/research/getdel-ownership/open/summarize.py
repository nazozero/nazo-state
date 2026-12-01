"""Print per-cell medians and paired CPU ratios for runs passing #73 CPU qualification."""
from collections import defaultdict
import csv
from pathlib import Path
from statistics import median
import sys

rows = list(csv.DictReader(Path(sys.argv[1]).open()))
cells = defaultdict(list)
for r in rows:
    cells[int(r["rate"]), int(r["fence"]), r["engine"]].append(r)

def cpu(r):
    return int(r["cpu_ns_raw"]) / int(r["offered"])

def mid(rows, field):
    return median(float(r[field]) for r in rows)

def qualified(rows):
    return [r for r in rows if r["qualified"] == "1"]

for rate in (60000, 200000):
    for fence in (0, 1):
        for engine in ("nazo", "kevy", "noop"):
            cell = cells[rate, fence, engine]
            good = qualified(cell)
            cpu_mid = f"{median(cpu(r) for r in good):.1f}" if good else "—"
            cutoff = median(100 * int(r["in_deadline"]) / int(r["offered"]) for r in cell)
            print(f"| {rate} | {fence} | {engine} | {len(good)}/{len(cell)} | {cpu_mid} | "
                  f"{cutoff:.3f} | {mid(cell,'api_p999_ns')/1000:.3f} | "
                  f"{mid(cell,'queue_p999_ns')/1e6:.3f} | {mid(cell,'e2e_p999_ns')/1e6:.3f} | "
                  f"{mid(cell,'after_rss_kib')/1024:.2f}/{mid(cell,'after_pss_kib')/1024:.2f} |")
        nazo = {r["rep"]: r for r in qualified(cells[rate, fence, "nazo"])}
        kevy = {r["rep"]: r for r in qualified(cells[rate, fence, "kevy"])}
        ratios = [cpu(nazo[i]) / cpu(kevy[i]) for i in sorted(nazo.keys() & kevy.keys())]
        if ratios:
            print(f"paired qualified CPU N/K {rate=} {fence=} median={median(ratios):.4f}, "
                  f"rounds={[round(r,4) for r in ratios]}")
