"""Isolate the published store's allocation-weighted admission window."""
import argparse
import csv
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bench import run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("fixed", "weighted", "db_root", "output"):
        parser.add_argument(arg)
    args = parser.parse_args()
    arms = [("fixed64", args.fixed), ("weighted", args.weighted)]
    cases = [
        ("INCR", 16, 16, 64),
        ("INCR", 4, 16, 64),
        ("INCR", 16, 1, 64),
        ("EXPIRE", 4, 16, 12),
        ("MSET", 4, 16, 12),
    ]
    with open(args.output, "w", newline="") as output:
        writer = csv.writer(output)
        writer.writerow(
            "window command callers depth batches round qps batch_p99_us cpu_us "
            "pss_before_kib pss_after_kib wal_bytes peak_rss_kib".split()
        )
        for index in range(6):
            for command, callers, depth, batches in cases:
                for label, executable in (arms if index % 2 == 0 else reversed(arms)):
                    result = run(executable, False, "sync", command, depth, callers,
                                 batches, args.db_root, "published")
                    writer.writerow([label, command, callers, depth, batches, index + 1, *result])
                    output.flush()


if __name__ == "__main__":
    main()
