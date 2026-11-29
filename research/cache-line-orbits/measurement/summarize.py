#!/usr/bin/env python3
"""Validate source-bound raw files and summarize complete rounds, never best-of.

Run after the measurement subprocesses finish. The accepted set excludes the
historical C2 dictionary timings that predate the cyclic-miss correction.
This script performs no timing and does not infer confidence or PMU events.
"""
import collections
import csv
import hashlib
import json
from pathlib import Path
import statistics

ROOT = Path(__file__).resolve().parent.parent
RESULTS = ROOT / "results"
MANIFESTS = ["c3-runs.json", "c3-large-runs.json", "c5-runs.json", "c7-runs.json", "c8-runs.json", "memory-runs.json"]
STABLE = {"orbit", "explicit", "residue", "hashbrown_boxed", "word_orbit", "word_compact", "word_query", "word_explicit", "word_certificate", "word_certificate_two", "word_certificate_side", "btree_boxed"}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    datasets = []
    for name in MANIFESTS:
        manifest = json.loads((RESULTS / name).read_text())
        for run in manifest["runs"]:
            assert run["exit"] == 0, (name, run)
            datasets.append((name, manifest["source_checkpoint"], run["file"], run["csv_sha256"], run.get("target", "default"), run.get("RUSTFLAGS", manifest.get("RUSTFLAGS", ""))))
    line = json.loads((RESULTS / "line-latency-run.json").read_text())
    assert line["exit"] == 0
    datasets.append(("line-latency-run.json", line["source_checkpoint"], "line-latency.csv", line["csv_sha256"], "default", ""))
    summary = {
        "interpretation": "median/min/max of all recorded rounds; no confidence or per-operation tail claim",
        "historical_excluded": ["c2-generic-short.csv", "c2-generic-long.csv"],
        "datasets": [],
    }
    for manifest, source, filename, expected_digest, target, rustflags in datasets:
        path = RESULTS / filename
        assert digest(path) == expected_digest, f"raw hash changed: {filename}"
        with path.open() as f:
            rows = list(csv.DictReader(f))
        assert rows and all(None not in row and all(x is not None for x in row.values()) for row in rows), filename
        groups = collections.defaultdict(list)
        for row in rows:
            if "expected_checksum" in row:
                assert row["checksum"] == row["expected_checksum"], (filename, row)
            if row.get("address_checks", "0") != "0" and "address_changes" in row and row["structure"] in STABLE:
                assert row["address_changes"] == "0", (filename, row)
            if "expected_final_increments" in row:
                assert row["expected_final_increments"] == row["actual_final_increments"], (filename, row)
            if "ns_per_op" in row:
                keys, value = ["structure", "key_bytes", "n", "scenario"], "ns_per_op"
            elif "ns_per_operation" in row:
                keys, value = ["cell_count", "workload", "variant"], "ns_per_operation"
            elif "wall_ns_per_operation" in row:
                keys, value = ["structure", "mode", "distribution", "threads", "keys"], "wall_ns_per_operation"
            elif "ns_per_load" in row:
                keys, value = ["cell_bytes", "mode"], "ns_per_load"
            else:
                assert "stage" in row, filename
                continue
            group = tuple((key, row[key]) for key in keys)
            groups[group].append(float(row[value]))
        record = {"file": filename, "manifest": manifest, "source_checkpoint": source, "target": target, "RUSTFLAGS": rustflags, "raw_sha256": expected_digest, "rows": len(rows), "groups": []}
        for group, values in groups.items():
            record["groups"].append({**dict(group), "rounds": len(values), "median_ns": statistics.median(values), "min_ns": min(values), "max_ns": max(values), "all_round_ns": values})
        if not groups:
            final = rows[-1]
            assert final["stage"] == "drop" and final["logical_live"] == final["requested_map_total_bytes"] == "0"
            assert final["values_created"] == final["values_dropped"]
            record["memory_endpoints"] = rows
        summary["datasets"].append(record)
    summary["validated_raw_rows"] = sum(x["rows"] for x in summary["datasets"])
    # Fixed expected shapes make an interrupted/partial C7 run visibly fail.
    sizes = {r["file"]: r["rows"] for r in summary["datasets"]}
    assert sizes["c7-word-small.csv"] == 567
    assert sizes["c7-word-large.csv"] == 150
    assert sizes["c8-word-small.csv"] == sizes["c8-native-word-small.csv"] == 225
    assert sizes["c8-word-large.csv"] == sizes["c8-native-word-large.csv"] == 75
    (RESULTS / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps({"datasets": len(summary["datasets"]), "validated_raw_rows": summary["validated_raw_rows"], "summary": "results/summary.json"}))


if __name__ == "__main__":
    main()
