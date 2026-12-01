"""Recompute process-CPU boundaries from the frozen 8bf23dce text receipts.

Run: python3 lifecycle_cost.py path/to/docs/research/getdel-ownership
Output ratios are A/B, paired on the original randomized block (rep).
"""

import csv
import hashlib
import io
import itertools
import sys
from pathlib import Path
from statistics import median

RECEIPTS = {
    "reclaim": "cc48848465c23a96a0486c57c936dca8fa2b7603588022bdb1c24493753493d4",
    "origin": "9db8570d22722e8928569099cb47f8c79e90fc9d446edb197b2d3496382ca332",
}
PRODUCERS = ("central", "same", "rotate")
REPS = range(5)


def load(directory, name):
    data = (directory / (name + ".csv")).read_bytes()
    if hashlib.sha256(data).hexdigest() != RECEIPTS[name]:
        raise ValueError(f"{name}: unexpected frozen receipt")
    rows = {}
    for row in csv.DictReader(io.StringIO(data.decode("utf-8"))):
        rep, stride, n = (int(row[k]) for k in ("rep", "sample", "n"))
        expected = 0 if stride == 0 else n // stride
        assert n == int(row["verified"]) == 524288 and int(row["workers"]) == 4
        assert int(row["samples"]) == int(row["release_samples"]) == expected
        key = (rep, stride, row["engine"], row["op"], row["producer"])
        assert key not in rows
        setup, delete, audited = (int(row[k]) for k in (
            "setup_process_ns", "process_ns", "incl_oracle_process_ns"
        ))
        assert 0 < setup and 0 < delete and setup + delete <= audited
        rows[key] = (delete / n, (setup + delete) / n, audited / n)
    engines = ("nazo", "kevy") if name == "reclaim" else ("nazo",)
    assert set(rows) == set(itertools.product(
        REPS, (0, 4), engines, ("getdel", "hold"), PRODUCERS
    ))
    return rows


def report(writer, name, rows, label, lhs, rhs):
    # Only untimed immediate-return/drop runs qualify for the primary CPU path.
    pairs = [(rows[(r, 0, lhs[0], "getdel", lhs[1])],
              rows[(r, 0, rhs[0], "getdel", rhs[1])]) for r in REPS]
    for i, stage in enumerate(("delete_through_drop", "create_through_drop",
                               "including_oracle_and_teardown")):
        ratios = [left[i] / right[i] for left, right in pairs]
        stats = (median(a[i] for a, _ in pairs), median(b[i] for _, b in pairs),
                 median(ratios), min(ratios), max(ratios))
        writer.writerow([name, label, stage, *(f"{v:.3f}" for v in stats),
                         sum(v < 1 for v in ratios), len(ratios)])


def main():
    directory = Path(sys.argv[1])
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(("driver", "contrast_A_over_B", "boundary", "A_ns_per_op",
                     "B_ns_per_op", "median_paired_ratio", "min_ratio",
                     "max_ratio", "A_lower", "pairs"))
    reclaim = load(directory, "reclaim")
    for source in PRODUCERS:
        report(writer, "reclaim", reclaim, f"nazo/kevy:{source}",
               ("nazo", source), ("kevy", source))
    report(writer, "origin", load(directory, "origin"), "central/rotate:nazo",
           ("nazo", "central"), ("nazo", "rotate"))


if __name__ == "__main__":
    main()
