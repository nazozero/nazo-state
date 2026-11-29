#!/usr/bin/env python3
"""Separate arithmetic check of small C1 CSVs; no raw records or benchmark."""
import collections
import csv
import hashlib
import json
import math
import os
from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
ROUND = ROOT / "research/33-full-engine-round8"
DATA = ROUND / "results/processed-c1"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def rows(name):
    with (DATA / name).open(newline="") as stream:
        return list(csv.DictReader(stream))


def equal(actual, expected):
    if expected is None:
        assert actual == "", (actual, expected)
    else:
        assert actual != "" and math.isclose(float(actual), expected, rel_tol=1e-12, abs_tol=1e-9), (actual, expected)


def main():
    os.sched_setaffinity(0, {0})
    receipt = json.loads((DATA / "C1_RECEIPT.json").read_bytes())
    for name, wanted in receipt["output_sha256"].items():
        assert sha(DATA / name) == wanted, name
    assert sha(ROUND / "MEASUREMENTS_C1.md") == receipt["markdown_sha256"]
    observations, summary, pairs = rows("C1_OBSERVATIONS.csv"), rows("C1_SUMMARY.csv"), rows("C1_PAIRS.csv")
    assert (len(observations), len(summary), len(pairs)) == (281, 188, 186)
    by_id = {row["id"]: row for row in observations}
    assert len(by_id) == 281 and set(by_id) == {f"{i:03}" for i in range(282)} - {"164"}
    groups = collections.defaultdict(list)
    for row in observations:
        groups[(row["segment"].upper(), row["case"], row["backend"], row["phase"])].append(row)
    assert len(groups) == 188
    numeric_checks = metadata_checks = pair_checks = 0
    for row in summary:
        key = tuple(row[name] for name in ("segment", "case", "backend", "phase"))
        inputs = sorted(groups.pop(key), key=lambda r: int(r["repeat"]))
        assert row["repeats"] == ";".join(r["repeat"] for r in inputs)
        assert row["job_ids"] == ";".join(r["id"] for r in inputs)
        assert int(row["n_runs"]) == len(inputs)
        assert {r["comparison_scope"] for r in inputs} == {row["comparison_scope"]}
        if row["phase"] == "throughput":
            assert [r["repeat"] for r in inputs] == (["0", "1"] if key[0] == "ORIGINAL_NONEXCLUSIVE" else ["2"])
        for role in ("read", "write"):
            assert row[f"{role}_samples_by_repeat"] == ";".join(f"r{r['repeat']}:{r[role + '_samples']}" for r in inputs)
            assert int(row[f"{role}_p999_admitted_runs"]) == sum(r[f"{role}_p999_ns"] != "" for r in inputs)
            for r in inputs:
                assert (r[f"{role}_p999_ns"] != "") == (int(r[f"{role}_samples"]) >= 100000)
        metadata_checks += 9
        derived = []
        for item in inputs:
            n, wall, cpu, worker = (float(item[k]) for k in ("operations", "phase_ns", "phase_cpu_ns", "worker_cpu_ns"))
            derived.append(dict(item,
                phase_cpu_equivalent_cores=cpu / wall,
                worker_cpu_ns_per_op=worker / n,
                process_minus_worker_cpu_ns=cpu - worker,
                voluntary_switches_per_million_ops=float(item["worker_voluntary_switches"]) * 1000000 / n,
                involuntary_switches_per_million_ops=float(item["worker_involuntary_switches"]) * 1000000 / n,
                max_start_lag_fraction=float(item["max_start_lag_ns"]) / wall,
                finish_spread_fraction=float(item["finish_spread_ns"]) / wall))
        for name in row:
            if not name.endswith("_observations"):
                continue
            metric = name.removesuffix("_observations")
            values = sorted(float(r[metric]) for r in derived if r[metric] != "")
            count = len(values)
            assert int(row[name]) == count
            median = ((values[(count - 1) // 2] + values[count // 2]) / 2) if count else None
            for suffix, expected in (("median", median), ("min", values[0] if count else None), ("max", values[-1] if count else None)):
                equal(row[metric + "_" + suffix], expected)
                numeric_checks += 1
            numeric_checks += 1
    assert not groups
    missing = []
    for pair in pairs:
        if pair["available"] != "True":
            missing.append(pair)
            continue
        left, right = by_id[pair["left_id"]], by_id[pair["right_id"]]
        for field in ("case", "phase", "repeat", "segment", "comparison_scope"):
            assert left[field] == right[field] == pair[field]
        assert pair["left_backend"] == left["backend"] and pair["right_backend"] == right["backend"]
        for name in pair:
            if not name.endswith("_right_over_left"):
                continue
            metric = name.removesuffix("_right_over_left")
            a, b = left[metric], right[metric]
            assert pair["left_" + metric] == a and pair["right_" + metric] == b
            expected = float(b) / float(a) if a != "" and b != "" and float(a) else None
            equal(pair[name], expected)
            pair_checks += 3
    assert len(missing) == 1 and missing[0]["missing_ids"] == "164"
    result = dict(status="passed", method="separate arithmetic implementation; same audit agent, not a second-person review",
        raw_histogram_records_read=False, benchmarks_executed=False,
        observations=281, aggregate_groups=188, numeric_cells_checked=numeric_checks,
        metadata_checks=metadata_checks, paired_value_checks=pair_checks,
        available_pair_rows=185, unavailable_pair_rows=1, missing_attempt="164",
        cross_segment_aggregation=False, locked_throughput_repetitions=1,
        checked_file_sha256={name: sha(DATA / name) for name in ("C1_RECEIPT.json", "C1_OBSERVATIONS.csv", "C1_SUMMARY.csv", "C1_PAIRS.csv")},
        markdown_sha256=sha(ROUND / "MEASUREMENTS_C1.md"), checker_sha256=sha(Path(__file__)))
    (DATA / "C1_SUMMARY_RECHECK.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
