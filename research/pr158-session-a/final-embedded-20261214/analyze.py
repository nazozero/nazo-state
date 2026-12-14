#!/usr/bin/env python3
"""Summarize a frozen A embedded panel without selecting or discarding windows."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
import statistics as st


FIELDS = ("surface", "op", "n", "size", "batches")
METRICS = ("qps", "cpu_ns_per_op", "p99_ns", "p999_ns", "pss_kib", "rss_kib")


def key(cell):
    return tuple(cell[x] for x in FIELDS)


def label(cell):
    return "/".join(map(str, cell[:4]))


def units(cell):
    if cell[0] == "life":
        return "connections/s", "16-connection batch ns"
    if cell[0] in ("commands", "request"):
        return "commands/s", "16-command batch ns"
    return "calls/s", "sampled full-call ns"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("panel", type=Path)
    args = ap.parse_args()
    out = args.panel
    plan = json.loads((out / "plan.json").read_text())
    isolation = json.loads((out / "isolation.json").read_text())
    rows = [json.loads(x) for x in (out / "raw.jsonl").read_text().splitlines()]
    assert len(rows) == len(plan["rows"]) == 912, (len(rows), len(plan["rows"]))
    assert isolation["passed"] and not isolation["foreign"], isolation
    groups = {}
    for i, row in enumerate(rows):
        assert row["complete"] and row["index"] == i
        assert all(row[k] == plan["rows"][i][k] for k in ("round", "arm", "cell"))
        assert row["work"] == row["cell"]["n"] * row["cell"]["batches"] * 16
        row["pss_kib"] = row["memory_kib"]["Pss"]
        row["rss_kib"] = row["memory_kib"]["Rss"]
        for metric in METRICS:
            assert row[metric] > 0, (i, metric, row[metric])
        group = groups.setdefault(key(row["cell"]), {})
        assert row["round"] not in group.setdefault(row["arm"], {})
        group[row["arm"]][row["round"]] = row
    assert len(groups) == 44
    absolute, paired = [], []
    detail = []
    for cell, arms in sorted(groups.items()):
        throughput_unit, latency_unit = units(cell)
        for arm, rounds in arms.items():
            assert set(rounds) == set(range(6)), (cell, arm, rounds.keys())
            record = dict(zip(FIELDS, cell), arm=arm, throughput_unit=throughput_unit,
                          latency_unit=latency_unit)
            record.update({metric: st.median(r[metric] for r in rounds.values()) for metric in METRICS})
            record["elapsed_seconds"] = st.median(r["elapsed_ns"] / 1e9 for r in rounds.values())
            absolute.append(record)
        for candidate, reference in (("candidate", "pr"), ("self", "pr"), ("candidate", "main")):
            if reference not in arms:
                continue
            record = dict(zip(FIELDS, cell), candidate=candidate, reference=reference,
                          throughput_unit=throughput_unit, latency_unit=latency_unit)
            values = {}
            for metric in METRICS:
                ratios = [arms[candidate][i][metric] / arms[reference][i][metric] for i in range(6)]
                differences = [arms[candidate][i][metric] - arms[reference][i][metric] for i in range(6)]
                values[metric] = {"ratios": ratios, "median_ratio": st.median(ratios),
                                  "median_difference": st.median(differences),
                                  "better": sum((r > 1 if metric == "qps" else r < 1) for r in ratios),
                                  "worse": sum((r < 1 if metric == "qps" else r > 1) for r in ratios)}
                record[metric + "_ratio"] = st.median(ratios)
                record[metric + "_delta"] = st.median(differences)
                record[metric + "_better"] = values[metric]["better"]
                record[metric + "_worse"] = values[metric]["worse"]
            paired.append(record)
            detail.append({"cell": dict(zip(FIELDS, cell)), "candidate": candidate,
                           "reference": reference, "metrics": values})
    for name, records in (("absolute", absolute), ("paired", paired)):
        with (out / (name + ".csv")).open("w", newline="") as file:
            writer = csv.DictWriter(file, fieldnames=list(records[0]))
            writer.writeheader()
            writer.writerows(records)
    summary = {
        "windows": len(rows), "cells": len(groups), "rounds": 6,
        "isolation": isolation, "cpus": plan["cpus"],
        "commits": {arm: r["commit"] for arm, r in plan["builds"].items()},
        "raw_sha256": hashlib.sha256((out / "raw.jsonl").read_bytes()).hexdigest(),
        "method": "median of within-round ratios; all windows and all adverse observations retained; no A/A subtraction",
        "latency_units": {s: units((s,))[1] for s in ("native", "owners", "commands", "request", "life")},
        "memory_boundary": "post-window process PSS/RSS includes driver, keys, samples and linked code; not solely engine allocation or peak RSS",
        "paired": detail,
    }
    (out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    lines = ["# A embedded default release acceptance measurements", "",
             f"{len(rows)} verified windows; 44 cells × 6 rounds; paired ratio medians. All observations retained.", "",
             "Native/owners P99 samples one complete call per 16 calls. Commands/request P99 measures a batch of 16 commands; lifecycle P99 measures 16 complete connection lifecycles. No batch percentile is divided or relabeled as a call percentile.", "",
             "Lifecycle throughput counts connections; retain executes 32 PING commands before dropping each connection. Process PSS/RSS includes drivers, values, sample arrays and linked code. It is not the engine's owned-allocation counter or process peak RSS.", ""]
    for candidate, reference in (("candidate", "pr"), ("candidate", "main"), ("self", "pr")):
        lines += [f"## {candidate} / {reference}", "",
                  "| Cell: surface/op/callers/value B | Throughput Δ | CPU/unit Δ | P99 Δ | P99.9 Δ | PSS Δ KiB | Throughput better/6 |", "|---|---:|---:|---:|---:|---:|---:|"]
        for r in paired:
            if (r["candidate"], r["reference"]) != (candidate, reference):
                continue
            pct = lambda m: f"{(r[m + '_ratio'] - 1) * 100:+.2f}%"
            lines.append(f"| {label(key(r))} | {pct('qps')} | {pct('cpu_ns_per_op')} | {pct('p99_ns')} | {pct('p999_ns')} | {r['pss_kib_delta']:+.1f} | {r['qps_better']} |")
        lines.append("")
    (out / "RESULTS.md").write_text("\n".join(lines) + "\n")
    print(json.dumps({k: summary[k] for k in ("windows", "cells", "rounds", "cpus", "commits", "raw_sha256")}))


if __name__ == "__main__":
    main()
