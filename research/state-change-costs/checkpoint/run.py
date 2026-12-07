"""Pair fresh processes and reopen each snapshot with the opposite release."""
import csv
import os
from pathlib import Path
import shutil
import statistics
import subprocess
import sys
import tempfile

out = Path(sys.argv[1]).resolve()
fixtures = out / "fixtures"
fixtures.mkdir()
shapes = ["permanent", "sparse", "dense", "stale"]
arms = ["base", "candidate"]


def run(arm, phase, shape, directory):
    return subprocess.check_output(
        [out / ("probe-" + arm), phase, shape, directory], text=True
    ).strip()


for shape in shapes:
    run("base", "seed", shape, fixtures / shape)

metrics = ["checkpoint_ns", "checkpoint_cpu_ns", "writer_ns", "extra_rss_kib"]
by_shape = {shape: {arm: [] for arm in arms} for shape in shapes}
with (out / "processes.csv").open("w", newline="") as stream:
    csv_out = csv.writer(stream)
    csv_out.writerow(["shape", "round", "order", "arm", "checkpoint_start_ns",
                      "checkpoint_end_ns", "checkpoint_cpu_ns", "writer_start_ns",
                      "writer_end_ns", "rss_before_kib", "rss_peak_kib"])
    for pair in range(8):
        for j in range(len(shapes)):
            index = (j + pair) % len(shapes)
            shape = shapes[index]
            order = arms if (pair + index) % 2 == 0 else arms[::-1]
            for pos, arm in enumerate(order):
                with tempfile.TemporaryDirectory(dir=fixtures) as name:
                    work = Path(name) / "store"
                    shutil.copytree(fixtures / shape, work)
                    line = run(arm, "measure", shape, work)
                    a, b, cpu, w, e, rss, peak = map(int, line.split(","))
                    csv_out.writerow([shape, pair + 1, pos + 1, arm, a, b, cpu, w, e, rss, peak])
                    stream.flush()
                    run("base" if arm == "candidate" else "candidate", "verify", shape, work)
                    by_shape[shape][arm].append((b-a, cpu, e-w, peak-rss, a <= w < b))

with (out / "summary.csv").open("w", newline="") as stream:
    summary = csv.writer(stream)
    summary.writerow(["shape", "metric", "baseline_median", "candidate_median",
                      "median_paired_ratio", "pairs_lower", "pairs",
                      "base_writer_overlaps", "candidate_writer_overlaps"])
    for shape, results in by_shape.items():
        a, b = (results[arm] for arm in arms)
        for j, metric in enumerate(metrics):
            x, y = [r[j] for r in a], [r[j] for r in b]
            ratios = [yy / xx for xx, yy in zip(x, y) if xx > 0]
            summary.writerow([shape, metric, statistics.median(x), statistics.median(y),
                              statistics.median(ratios) if ratios else "",
                              sum(yy < xx for xx, yy in zip(x, y)), len(x),
                              sum(r[-1] for r in a), sum(r[-1] for r in b)])
print((out / "summary.csv").read_text())

with (out / "clock.log").open("w") as log:
    for fmt in ["ordinary", "extent"]:
        for checker, verifier in [("candidate", "base"), ("base", "candidate")]:
            with tempfile.TemporaryDirectory(dir=out) as name:
                path = Path(name)
                env = dict(os.environ, LD_PRELOAD=str(out / "wall.so"),
                           MOCK_NEGATIVE_WALL=str(path / "negative"))
                for arm, phase in [("base", "seed"), (checker, "rewind"), (verifier, "verify")]:
                    print(arm, end=" ", file=log, flush=True)
                    subprocess.run([out / ("clock-" + arm), path / "store", fmt, phase],
                                   env=env, stdout=log, check=True)
print((out / "clock.log").read_text())
