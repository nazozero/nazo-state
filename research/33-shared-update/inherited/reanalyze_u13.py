"""Recompute U13's ownership contrasts from its frozen per-process rows.

From this directory run: python3 reanalyze_u13.py
Inputs, sample definitions and interpretation are documented in INHERITED.md.
"""
import csv
import hashlib
import itertools
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent
SOURCE_SHA256 = "289b622ded13447e660aaf60a278fb316762e8b8e709585b499524c54744edeb"
METRICS = {
    "ops_per_sec": "untimed",
    "cpu_ns_per_op": "untimed",
    "sample_p95_ns": "sampled",
    "sample_p99_ns": "sampled",
    "sample_p999_ns": "sampled",
}
ENGINES = ("nazo", "kevy")
LAYOUTS = ("owned", "same", "offset")
REPS = range(4)


def load_results():
    path = HERE / "u13-results.csv"
    assert hashlib.sha256(path.read_bytes()).hexdigest() == SOURCE_SHA256
    with path.open(newline="") as source:
        rows = list(csv.DictReader(source))
    assert len(rows) == 54
    rows = [row for row in rows if row["mode"] != "exact-oracle"]
    by_trial = {
        (r["engine"], r["layout"], r["mode"], int(r["rep"])): r for r in rows
    }
    expected = set(itertools.product(ENGINES, LAYOUTS, ("sampled", "untimed"), REPS))
    assert set(by_trial) == expected and len(rows) == len(expected)
    for (_, _, mode, rep), row in by_trial.items():
        assert int(row["calls"]) == 2097152 and int(row["seed"]) == 707 + rep
        assert int(row["sample_count"]) == (131072 if mode == "sampled" else 0)
    return by_trial


def vector(rows, engine, layout, metric):
    return [float(rows[engine, layout, METRICS[metric], rep][metric]) for rep in REPS]


def divide(a, b):
    return [x / y for x, y in zip(a, b, strict=True)]


def summarize(kind, metric, numerator, denominator, a, b):
    ratios = divide(a, b)
    return {
        "contrast": kind, "metric": metric, "numerator": numerator,
        "denominator": denominator, "median_numerator": median(a),
        "median_denominator": median(b), "ratio_of_medians": median(a) / median(b),
        **{f"rep_{rep}_ratio": ratios[rep] for rep in REPS},
        "median_of_rep_ratios": median(ratios), "min_ratio": min(ratios),
        "max_ratio": max(ratios), "below_one": sum(r < 1 for r in ratios),
        "above_one": sum(r > 1 for r in ratios),
    }


def main():
    rows = load_results()
    out = []
    for metric in METRICS:
        for layout in LAYOUTS:
            n, k = [vector(rows, e, layout, metric) for e in ENGINES]
            out.append(summarize("cross_engine", metric, f"nazo.{layout}",
                                 f"kevy.{layout}", n, k))
        for layout in LAYOUTS[1:]:
            effects = []
            for engine in ENGINES:
                arm = vector(rows, engine, layout, metric)
                ref = vector(rows, engine, "owned", metric)
                effects.append(divide(arm, ref))
                out.append(summarize("within_table", metric, f"{engine}.{layout}",
                                     f"{engine}.owned", arm, ref))
            out.append(summarize("interaction", metric, f"nazo.{layout}/owned",
                                 f"kevy.{layout}/owned", *effects))
    with (HERE / "u13-contrasts.csv").open("w", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=list(out[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(out)


if __name__ == "__main__":
    main()
