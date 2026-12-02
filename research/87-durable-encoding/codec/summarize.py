"""Combine per-process measurements. Keep allocation-instrumented timing separate."""
import csv
import pathlib
import statistics
import sys

root = pathlib.Path(sys.argv[1])
inputs = sorted(root.glob("timing-*.tsv"))
assert len(inputs) == 7
def load(path):
    with path.open() as f:
        return list(csv.DictReader(f, delimiter="\t"))
grouped = {}
for path in inputs:
    rows = load(path)
    assert len(rows) == 86
    for row in rows:
        grouped.setdefault((row["case"], row["method"]), []).append(row)
alloc = {(r["case"], r["method"]): r for r in load(root / "alloc.tsv")}
with (root / "summary.tsv").open("w") as f:
    out = csv.writer(f, delimiter="\t", lineterminator="\n")
    out.writerow(["case", "method", "frame_B_mean", "enc_cpu_ns_median", "enc_cpu_ns_min", "enc_cpu_ns_max", "dec_cpu_ns_median", "dec_cpu_ns_min", "dec_cpu_ns_max", "enc_alloc_calls", "dec_alloc_calls", "enc_requested_B", "dec_requested_B", "compressed_of_96"])
    for key, rows in grouped.items():
        assert len(rows) == 7
        assert all(r["B_per_frame"] == rows[0]["B_per_frame"] for r in rows)
        collect = lambda col: [float(r[col]) for r in rows]
        stats = lambda x: [f"{stat(x):.2f}" for stat in (statistics.median, min, max)]
        out.writerow([*key, rows[0]["B_per_frame"], *stats(collect("enc_cpu_ns")), *stats(collect("dec_cpu_ns")), *[alloc[key][col] for col in ["enc_alloc_calls","dec_alloc_calls","enc_requested_B","dec_requested_B"]], rows[0]["compressed_frames"]])
