#!/usr/bin/env python3
"""Validate source-bound raw files and summarize complete rounds, never best-of.

Run after the measurement subprocesses finish. The accepted set excludes the
historical C2 dictionary timings that predate the cyclic-miss correction.
This script performs no timing and does not infer confidence or PMU events.
"""
import collections
import csv
import hashlib
import itertools
import json
from pathlib import Path
import statistics

ROOT = Path(__file__).resolve().parent.parent
RESULTS = ROOT / "results"
MANIFESTS = ["c3-runs.json", "c3-large-runs.json", "c5-runs.json", "c7-runs.json", "c8-runs.json", "memory-runs.json"]
STABLE = {"orbit", "explicit", "residue", "hashbrown_boxed", "word_orbit", "word_compact", "word_query", "word_explicit", "word_certificate", "word_certificate_two", "word_certificate_side", "btree_boxed"}
WORD_COLUMNS = (
    "structure,key_kind,key_bytes,n,scenario,round,operations,elapsed_ns,ns_per_op,"
    "batch_logical_operations,batches,batch_p50_ns_per_op,batch_p95_ns_per_op,"
    "batch_p99_ns_per_op,batch_p999_ns_per_op,checksum,expected_checksum,"
    "reported_capacity,process_rss_kib,process_pss_kib,address_checks,address_changes,"
    "directory_allocation_bytes,auxiliary_allocation_bytes,node_allocation_payload_bytes,"
    "stored_key_buffer_bytes,cumulative_survivor_transfers,"
    "cumulative_modeled_descriptor_store_bytes,cumulative_overflow_updates,"
    "cumulative_node_allocations,cumulative_rehashes,"
    "cumulative_moved_survivor_events,cumulative_pair_swaps"
).split(",")
C7_ALL = (
    "word_orbit", "word_compact", "word_query", "word_certificate",
    "word_certificate_side", "word_explicit", "hashbrown_boxed",
    "hashbrown_inline", "btree_boxed",
)
C8_CONTROLS = (
    "word_certificate", "word_certificate_two", "word_certificate_side",
    "word_explicit", "hashbrown_boxed",
)
READ_SCENARIOS = ("hit", "miss", "dependent")
# Frozen protocol declarations, rather than dimensions inferred from observed rows.
# Each tuple is (sizes, rounds, active structures in compiled order, scenarios).
WORD_MATRICES = {
    "c7-word-small.csv": (
        (128, 16384, 262144), 3, C7_ALL,
        ("hit", "miss", "hot", "dependent", "replace", "churn", "grow_after_8"),
    ),
    "c7-word-large.csv": (
        (8388608,), 5,
        ("word_query", "word_certificate", "word_certificate_side", "word_explicit", "hashbrown_boxed"),
        ("hit", "miss", "dependent", "replace", "churn", "grow_after_8"),
    ),
    "c8-word-small.csv": ((128, 16384, 262144), 5, C8_CONTROLS, READ_SCENARIOS),
    "c8-word-large.csv": ((8388608,), 5, C8_CONTROLS, READ_SCENARIOS),
    "c8-native-word-small.csv": ((128, 16384, 262144), 5, C8_CONTROLS, READ_SCENARIOS),
    "c8-native-word-large.csv": ((8388608,), 5, C8_CONTROLS, READ_SCENARIOS),
}


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def option_value(command, option):
    """Read an unambiguous manifest argv option in split or equals form."""
    values = []
    for index, token in enumerate(command):
        if token == option:
            assert index + 1 < len(command), ("missing option value", option, command)
            values.append(command[index + 1])
        elif token.startswith(option + "="):
            values.append(token[len(option) + 1:])
    assert len(values) <= 1, ("duplicate option", option, command)
    assert not values or values[0] and not values[0].startswith("--"), ("missing option value", option, command)
    return values[0] if values else None


def declared_rounds(command):
    value = option_value(command, "--rounds")
    assert value is not None, ("timing command must declare --rounds", command)
    count = int(value)
    assert count > 0, ("nonpositive round count", command)
    return count


def validate_columns(filename, columns):
    assert columns and all(columns), (filename, "missing column name")
    assert len(columns) == len(set(columns)), (filename, "duplicate column name")
    if filename in WORD_MATRICES:
        assert columns == WORD_COLUMNS, (filename, "expected exact 33-column word schema")


def validate_round_ids(filename, groups, command):
    expected = list(range(declared_rounds(command)))
    for group, ids in groups.items():
        assert len(ids) == len(set(ids)), (filename, group, "duplicate round", ids)
        assert sorted(ids) == expected, (filename, group, "incomplete round IDs", ids, expected)


def validate_word_matrix(filename, rows, command):
    if filename not in WORD_MATRICES:
        return
    sizes, rounds, active, scenarios = WORD_MATRICES[filename]
    requested_sizes = option_value(command, "--sizes")
    assert requested_sizes is not None, (filename, "missing declared sizes")
    assert tuple(map(int, requested_sizes.split(","))) == sizes, (filename, "declared sizes changed")
    assert declared_rounds(command) == rounds, (filename, "declared rounds changed")
    requested_filter = option_value(command, "--filter")
    if requested_filter is None:
        assert active == C7_ALL, (filename, "missing declared filter")
    else:
        names = requested_filter.split(",")
        assert len(names) == len(set(names)) and set(names) == set(active), (filename, "declared active set changed")
    requested_scenarios = option_value(command, "--scenarios")
    if requested_scenarios is None:
        assert filename == "c7-word-small.csv", (filename, "missing declared scenarios")
    else:
        names = ["grow_after_8" if name == "grow" else name for name in requested_scenarios.split(",")]
        assert len(names) == len(set(names)) and set(names) == set(scenarios), (filename, "declared scenario set changed")

    actual = [(int(row["n"]), int(row["round"]), row["structure"], row["scenario"]) for row in rows]
    expected = set(itertools.product(sizes, range(rounds), active, scenarios))
    assert len(actual) == len(set(actual)), (filename, "duplicate matrix row")
    assert set(actual) == expected, (filename, "incomplete or unexpected matrix combinations")
    # A structure's scenarios must form one block. Comparing the complete block
    # sequence also checks size/round order and prevents interleaving from being
    # hidden by a first-occurrence-only order check.
    actual_blocks = [key for key, _ in itertools.groupby(item[:3] for item in actual)]
    expected_blocks = [
        (n, round_id, active[(round_id + offset) % len(active)])
        for n in sizes
        for round_id in range(rounds)
        for offset in range(len(active))
    ]
    assert actual_blocks == expected_blocks, (filename, "active-list rotation or block order mismatch")


def main():
    datasets = []
    for name in MANIFESTS:
        manifest = json.loads((RESULTS / name).read_text())
        for run in manifest["runs"]:
            assert run["exit"] == 0, (name, run)
            datasets.append((name, manifest["source_checkpoint"], run["file"], run["csv_sha256"], run.get("target", "default"), run.get("RUSTFLAGS", manifest.get("RUSTFLAGS", "")), run["command"]))
    line = json.loads((RESULTS / "line-latency-run.json").read_text())
    assert line["exit"] == 0
    datasets.append(("line-latency-run.json", line["source_checkpoint"], "line-latency.csv", line["csv_sha256"], "default", "", line["command"]))
    summary = {
        "interpretation": "median/min/max of all recorded rounds; no confidence or per-operation tail claim",
        "historical_excluded": ["c2-generic-short.csv", "c2-generic-long.csv"],
        "datasets": [],
    }
    for manifest, source, filename, expected_digest, target, rustflags, command in datasets:
        path = RESULTS / filename
        assert digest(path) == expected_digest, f"raw hash changed: {filename}"
        with path.open() as f:
            reader = csv.DictReader(f)
            validate_columns(filename, reader.fieldnames)
            rows = list(reader)
        assert rows and all(None not in row and all(x is not None for x in row.values()) for row in rows), filename
        validate_word_matrix(filename, rows, command)
        groups = collections.defaultdict(list)
        round_ids = collections.defaultdict(list)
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
            round_ids[group].append(int(row["round"]))
        if groups:
            validate_round_ids(filename, round_ids, command)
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
