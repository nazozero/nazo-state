"""Recompute trial rows from exact little-endian records: pre, acquire, rest, miss."""
import csv
import gzip
import math
from pathlib import Path
import statistics
import struct
import sys
import tarfile

root = Path(sys.argv[1])
rows = list(csv.DictReader((root / "runs.csv").open()))
out = []

def quantile(xs, p):
    return xs[math.ceil(len(xs) * p) - 1]

for r in rows:
    rep, layout, op, mode = (r[f] for f in ("rep", "layout", "operation", "mode"))
    calls, cpu, wall = (int(r[f]) for f in ("calls", "cpu_ns", "wall_ns"))
    base = dict(rep=rep, layout=layout, op=op, mode=mode, mops=calls*1000/wall,
                cpu_ns_op=cpu/calls, rss_kib=r["rss_kib"], pss_kib=r["pss_kib"], worker_cpu_ns_op=int(r["worker_cpu_ns"])/calls,
                voluntary_per_million=int(r["voluntary_switches"])*1e6/calls,
                involuntary_per_million=int(r["involuntary_switches"])*1e6/calls,
                worker_cpu_wall_fraction=int(r["worker_cpu_ns"])/int(r["worker_wall_ns"]))
    if mode != "0":
        name = f"{rep}-{layout}-{op}-{mode}.bin"
        raw = root / (name + ".gz")
        if raw.exists():
            data = gzip.decompress(raw.read_bytes())
        else:
            with tarfile.open(root / f"samples-{rep}.tar.xz", "r:xz") as archive:
                data = archive.extractfile(name).read()
        samples = list(struct.iter_unpack("<QQQB", data))
        assert len(samples) == calls // 64
        ordered = sorted(samples, key=lambda t: sum(t[:3]))
        times = [sum(t[:3]) for t in ordered]
        base.update(samples=len(samples), p95_ns=quantile(times,.95),
                    p99_ns=quantile(times,.99), p999_ns=quantile(times,.999))
        if mode == "2":
            base["miss_fraction"] = sum(t[3] for t in samples) / len(samples)
            for label, selected in (
                ("all", samples), ("top001", ordered[-math.ceil(len(samples)*.001):]),
                ("immediate", [r for r in samples if not r[3]]),
                ("retry", [r for r in samples if r[3]]),
            ):
                base[label + "_n"] = len(selected)
                if selected:
                    tot = sum(sum(x[:3]) for x in selected)
                    base[label+"_acquire_fraction"] = sum(x[1] for x in selected)/tot
                    base[label+"_acquire_p50_ns"] = statistics.median(x[1] for x in selected)
                    base[label+"_p50_ns"] = statistics.median(sum(x[:3]) for x in selected)
                    base[label+"_misses"] = sum(x[3] for x in selected)
    out.append(base)
keys = list(dict.fromkeys(k for row in out for k in row))
with (root / "trials.csv").open("w", newline="") as f:
    w = csv.DictWriter(f, fieldnames=keys); w.writeheader(); w.writerows(out)
groups = sorted({(r["layout"], r["op"], r["mode"]) for r in out})
with (root / "summary.csv").open("w", newline="") as f:
    w = csv.DictWriter(f,fieldnames=["layout","op","mode","runs"] + keys[4:]); w.writeheader()
    for layout,op,mode in groups:
        trials = [r for r in out if (r["layout"],r["op"],r["mode"])==(layout,op,mode)]
        med = {k:statistics.median(float(r[k]) for r in trials if k in r)
               for k in keys[4:] if any(k in r for r in trials)}
        w.writerow(dict(layout=layout,op=op,mode=mode,runs=len(trials),**med))
