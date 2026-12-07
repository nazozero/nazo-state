"""Compute paired ratios from the six archived jobs beside this file."""
import csv
import io
from pathlib import Path
from statistics import median
import sys
import tarfile

ROOT = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else Path(__file__).resolve().parent
out = csv.writer(sys.stdout, lineterminator="\n")
out.writerow(["panel", "case", "metric", "comparison", "valid_ratios",
              "median_ratio", "min_ratio", "max_ratio", "median_delta", "candidate_lower"])


def read(archive, filename):
    with tarfile.open(ROOT / (archive + ".tar.gz")) as tar:
        with tar.extractfile(filename) as stream:
            return list(csv.DictReader(io.TextIOWrapper(stream, encoding="utf-8")))


def compare(archive, filename, cases, arm, numerator, denominators, metrics):
    by_case = {}
    for row in read(archive, filename):
        case = "/".join(row[k] for k in cases)
        by_case.setdefault(case, {}).setdefault(row["round"], {})[row[arm]] = row
    for case, rounds in by_case.items():
        for base in denominators:
            pairs = [(arms[numerator], arms[base]) for arms in rounds.values()
                     if numerator in arms and base in arms]
            for metric in metrics:
                xs = [(float(a[metric]), float(b[metric])) for a, b in pairs
                      if a[metric] and b[metric] and float(b[metric]) > 0]
                if xs:
                    ratios = [a / b for a, b in xs]
                    out.writerow([archive, case, metric, numerator + "/" + base, len(xs),
                                  median(ratios), min(ratios), max(ratios),
                                  median(a - b for a, b in xs), sum(a < b for a, b in xs)])


if __name__ == "__main__":
    embedded = ["wall_ns", "phase_thread_cpu_ns", "sample_p95_ns", "sample_p99_ns",
                "sample_p999_ns", "pss_kib"]
    compare("embedded", "embedded.csv", ["mode", "phase"], "engine", "candidate",
            ["baseline"], embedded)
    compare("pair", "pair.csv", ["mode", "phase"], "engine", "candidate", ["baseline"], embedded)
    compare("fields", "fields/tx.csv", ["phase"], "arm", "candidate",
            ["native", "previous"], ["wall_ns", "cpu_ns", "p95_ns", "p99_ns", "p999_ns", "pss_kib"])
    compare("fields", "fields/fields.csv", ["mode", "logical_bytes"], "arm", "field",
            ["whole", "native"], ["wall_ns", "cpu_ns", "p95_ns", "p99_ns", "p999_ns",
                                   "directory_entry_bytes", "reopen_ns"])
    compare("layout", "refill.csv", ["scenario"], "arm", "candidate", ["main", "control", "prototype"],
            ["shrink_ns", "put_ns", "hit_ns", "take_ns", "filled_pss_kib", "returned_capacity_bytes"])
    compare("recovery", "recovery.csv", ["case", "mode"], "arm", "candidate",
            ["main", "prior", "private"], ["elapsed_ns", "cpu_ns", "hwm_kib", "pss_kib"])
    for r in read("tcp", "tcp/summary.csv"):
        out.writerow(["tcp", r["case"], r["metric"], r["comparison"], r["pairs"], r["median_ratio"],
                      r["min_ratio"], r["max_ratio"], r["median_delta"], r["candidate_lower"]])
