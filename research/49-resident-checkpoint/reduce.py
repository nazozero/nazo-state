#!/usr/bin/env python3
"""Verify the driver sidecars and archive the process panel and individual traces.

Usage: python3 reduce.py /path/to/run-output /path/to/evidence
Each .xz expands to ordered little-endian u64 triples (sent, API start, end),
in nanoseconds from the producer epoch. Planned time is row_index * GAP_NS.
"""
import argparse
import csv
import hashlib
import itertools
import lzma
from pathlib import Path
import shutil
from statistics import median
import struct

CASES = ("mixed", "read-only")
ARMS = ("baseline", "candidate")
QUANTILES = dict(p50_ns=500, p95_ns=950, p99_ns=990, p999_ns=999, max_ns=1000)
GAP_NS = 125_000
COMPLETIONS = 8192


def read_csv(path):
    with path.open(newline="") as f:
        return list(csv.DictReader(f))


def write_csv(path, rows):
    with path.open("w", newline="") as f:
        writer = csv.DictWriter(f, list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)


def verify_run(raw, spans, tails, window, phases, case):
    assert len(raw) == COMPLETIONS * 24
    intervals = [(int(s["start_ns"]), int(s["end_ns"])) for s in spans]
    checks = sorted((int(p["index"]), int(p["wall_ns"])) for p in phases if p["phase"] == "checkpoint")
    assert [(int(s["checkpoint"]), b-a) for s, (a, b) in zip(spans, intervals)] == checks
    assert len(intervals) == 8 and all(a < b for a, b in intervals)
    assert all(end <= start for (_, end), (start, _) in zip(intervals, intervals[1:]))

    values = {}
    last_end = 0
    for i, (sent, begin, end) in enumerate(struct.iter_unpack("<QQQ", raw)):
        planned = i * GAP_NS
        assert planned <= sent <= begin <= end
        op = "write" if case == "mixed" and i % 16 == 3 else "read"
        cohorts = ["all"]
        if any(a <= sent < b for a, b in intervals):
            cohorts.append("sent_during_checkpoint")
        for group in itertools.product(cohorts, ("all", op)):
            for m, delta in (("response", end-planned), ("sender_lag", sent-planned),
                             ("queue", begin-sent), ("api", end-begin)):
                values.setdefault((*group, m), []).append(delta)
        last_end = max(last_end, end)
    assert len(window) == 1
    observed = window[0]
    assert [int(observed[k]) for k in ("completed", "first_due_ns", "last_due_ns",
                                        "last_response_end_ns")] == [
        COMPLETIONS, 0, (COMPLETIONS-1)*GAP_NS, last_end]
    assert len(tails) == len(values)
    for row in tails:
        data = sorted(values.pop((row["cohort"], row["op"], row["metric"])))
        assert len(data) == int(row["count"])
        for col, p in QUANTILES.items():
            assert int(row[col]) == data[(len(data)*p+999)//1000-1]
    assert not values
    return COMPLETIONS*1e9/last_end


def describe(tails, windows):
    rows = []
    for case in CASES:
        metrics = [("all", "all", "window", "completed_ops_per_s")]
        metrics.extend(("all", "all", "response", q) for q in QUANTILES)
        metrics.extend(("all", "all", m, "p999_ns") for m in ("sender_lag", "queue", "api"))
        metrics.extend(("sent_during_checkpoint", "all", "response", q)
                       for q in ("p95_ns", "p99_ns", "p999_ns"))
        if case == "mixed":
            metrics.extend(("all", op, "response", "p999_ns") for op in ("read", "write"))
        for cohort, op, metric, q in metrics:
            values = {arm: [] for arm in ARMS}
            counts = {arm: [] for arm in ARMS}
            for rep, arm in itertools.product(range(1, 7), ARMS):
                if metric == "window":
                    row = windows[case, rep, arm]
                    value, count = float(row[q]), int(row["completed"])
                else:
                    row = tails[case, rep, arm, cohort, op, metric]
                    value, count = int(row[q])/1e6, int(row["count"])
                values[arm].append(value)
                counts[arm].append(count)
            ratios = [c/b for b,c in zip(values["baseline"], values["candidate"])]
            summary = dict(case=case, cohort=cohort, op=op, metric=metric,
                           statistic=q.removesuffix("_ns"), unit="op/s" if metric=="window" else "ms")
            for arm in ARMS:
                summary[arm+"_sample_n_min"] = min(counts[arm])
                summary[arm+"_sample_n_max"] = max(counts[arm])
                summary[arm+"_median"] = round(median(values[arm]), 6)
            summary["median_paired_candidate_over_baseline"] = round(median(ratios), 6)
            summary.update({f"ratio_rep_{i}":round(r, 6) for i,r in enumerate(ratios, 1)})
            rows.append(summary)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("evidence", type=Path)
    args = parser.parse_args()
    source, dest = args.output, args.evidence
    (dest/"traces").mkdir(parents=True, exist_ok=True)
    for name in ("process.csv", "phases.csv", "paired.csv", "run.json"):
        shutil.copyfile(source/name, dest/name)
    processes = read_csv(source/"process.csv")
    panel = {(row["case"], int(row["rep"]), row["arm"]) for row in processes}
    assert len(processes) == 72 and all(row["exit"] == "0" for row in processes)
    assert panel == set(itertools.product(("small", "boundary", "large", "ttl", *CASES),
                                          range(1,7), ARMS))
    all_phases = read_csv(source/"phases.csv")
    groups = {name:[] for name in ("tails", "windows", "spans")}
    indexed, windows, manifest = {}, {}, []
    for run in processes:
        case, rep, arm = run["case"], int(run["rep"]), run["arm"]
        if case not in CASES:
            continue
        name = f"{case}-{rep}-{arm}"
        stem = source/"phases"/name
        raw = stem.with_suffix(".events").read_bytes()
        tails = read_csv(stem.with_suffix(".tails.csv"))
        spans = read_csv(stem.with_suffix(".spans.csv"))
        window = read_csv(stem.with_suffix(".window.csv"))
        identity = {key:run[key] for key in ("case", "rep", "arm", "position")}
        phases = [p for p in all_phases if all(p[k] == v for k, v in identity.items())]
        throughput = verify_run(raw, spans, tails, window, phases, case)
        window[0]["completed_ops_per_s"] = throughput
        for group, rows in (("tails", tails), ("windows", window), ("spans", spans)):
            groups[group].extend({**identity, **r} for r in rows)
        windows[case, rep, arm] = window[0]
        for t in tails:
            indexed[case,rep,arm,t["cohort"],t["op"],t["metric"]] = t
        archive = Path("traces")/(name+".events.xz")
        compressed = lzma.compress(raw, format=lzma.FORMAT_XZ)
        (dest/archive).write_bytes(compressed)
        assert lzma.decompress((dest/archive).read_bytes()) == raw
        manifest.append({**identity, "archive":str(archive), "rows":len(raw)//24,
                         "raw_bytes":len(raw), "raw_sha256":hashlib.sha256(raw).hexdigest(),
                         "xz_bytes":len(compressed), "xz_sha256":hashlib.sha256(compressed).hexdigest()})
    assert len(manifest) == len(list((source/"phases").glob("*.events"))) == 24
    for group, rows in groups.items():
        write_csv(dest/(group+".csv"), rows)
    write_csv(dest/"traces.csv", manifest)
    write_csv(dest/"tails_summary.csv", describe(indexed, windows))


if __name__ == "__main__":
    main()
