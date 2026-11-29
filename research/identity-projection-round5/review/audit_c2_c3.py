#!/usr/bin/env python3
"""Recompute accepted C2/C3 evidence; never execute a benchmark or compiler."""

import csv
import hashlib
import itertools
import json
import math
from pathlib import Path
import re
import statistics
import subprocess

REPO = Path(__file__).resolve().parents[3]
ROOT = REPO / "research/identity-projection-round5"
REVIEW = ROOT / "review"
R3 = REPO.parent / "nazo-state-r3"
R2 = REPO.parent / "nazo-state-r2"
PREFIX = Path("research/identity-projection-round5")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def file_digest(path):
    return digest(path.read_bytes())


def check(condition, detail):
    if not condition:
        raise AssertionError(detail)


def load_rows(path):
    return [json.loads(line) for line in path.read_text().splitlines() if line]


def binding(name, checkout):
    folder = R3 / PREFIX / "results" / name
    manifest_file = folder / "manifest.json"
    manifest = json.loads(manifest_file.read_text())
    check(manifest["accepted"] and manifest["status"] == "completed", name)
    sources = {}
    for path, expected in manifest["source_sha256"].items():
        committed = subprocess.check_output(
            ["git", "show", f"{manifest['source_commit']}:{path}"], cwd=REPO
        )
        check(digest(committed) == expected, (name, "commit source", path))
        check(file_digest(checkout / path) == expected, (name, "checkout source", path))
        sources[path] = expected
    binary = checkout / manifest["binary_path"]
    check(file_digest(binary) == manifest["binary_sha256"], (name, "actual binary"))
    raw = {}
    for run in manifest["runs"]:
        check(run["accepted"] and run["exit_code"] == 0, (name, "run acceptance"))
        for stream in ["stdout", "stderr"]:
            path = R3 / PREFIX / run[stream]
            check(file_digest(path) == run[f"{stream}_sha256"], (name, stream))
            raw[run[stream]] = file_digest(path)
            copied = ROOT / run[stream]
            if copied.exists():
                check(file_digest(copied) == file_digest(path), (name, "copied raw", stream))
    check(file_digest(folder / "summary.json") == manifest["summary_sha256"], (name, "summary"))
    return manifest, folder, {
        "source_commit": manifest["source_commit"],
        "manifest_sha256": file_digest(manifest_file),
        "actual_binary_sha256": file_digest(binary),
        "actual_binary_path": str(binary),
        "source_sha256_verified_against_commit_and_checkout": sources,
        "raw_sha256_verified": raw,
        "summary_sha256_verified": manifest["summary_sha256"],
    }


def stats(row):
    return {key: int(value) for key, value in re.findall(r"(\w+): (\d+)", row["stats_debug"])}


def audit_map(name, checkout, sizes, maps, rounds, requested, build):
    manifest, folder, receipt = binding(name, checkout)
    phases = (["reserved_build"] if build else []) + [
        "hit", "miss", "dependent", "churn", "split", "split_hit", "split_miss", "split_dependent"
    ]
    check(manifest["selected_maps"] == maps, (name, "controls"))
    rows = load_rows(folder / "0-u64-timing.jsonl")
    expected = [(n, r, maps[(position + r) % len(maps)], phase)
                for n in sizes for r in range(rounds) for position in range(len(maps)) for phase in phases]
    actual = [(x["n"], x["round"], x["map"], x["scenario"]) for x in rows]
    check(actual == expected, (name, "complete ordered matrix"))
    groups, checksums = {}, {}
    for row in rows:
        n, phase = row["n"], row["scenario"]
        operations = 1 if phase == "split" else n if phase == "reserved_build" else ((requested + n - 1) // n) * n
        unit = "reserve_call" if phase == "split" else "insert_including_reservation" if phase == "reserved_build" else "delete_insert_pair" if phase == "churn" else "lookup"
        check(row["kind"] == "timing" and row["key"] == "u64", (name, "row type"))
        check(row["ops"] == operations and row["unit"] == unit, (name, "unit"))
        check(row["samples"] == (operations + 255) // 256 and row["batch"] == 256, (name, "batch"))
        check(row["position"] == (maps.index(row["map"]) - row["round"]) % len(maps), (name, "rotation"))
        check(row["main_records"] + row["overflow_records"] == n, (name, "occupancy"))
        check(row["checksum"] == row["expected"], (name, "checksum"))
        semantic = (n, phase)
        check(checksums.setdefault(semantic, row["checksum"]) == row["checksum"], (name, "cross-control/round checksum"))
        check(math.isfinite(row["ns_per_op"]) and row["elapsed_ns"] > 0, (name, "finite time"))
        check(abs(row["ns_per_op"] - row["elapsed_ns"] / operations) <= 0.00000051, (name, "elapsed denominator"))
        quantiles = [row[f"batch_p{p}_ns_per_op"] for p in [50, 95, 99, 999]]
        check(all(math.isfinite(v) and v >= 0 for v in quantiles) and quantiles == sorted(quantiles), (name, "batch quantiles"))
        groups.setdefault((n, phase, row["map"]), []).append(row)
    summary = []
    for (n, phase, mode), group in sorted(groups.items()):
        values = [x["ns_per_op"] for x in sorted(group, key=lambda x: x["round"])]
        summary.append({"key": "u64", "n": n, "scenario": phase, "map": mode,
                        "unit": group[0]["unit"], "round_ns_per_op": values,
                        "median_ns_per_op": statistics.median(values),
                        "min_ns_per_op": min(values), "max_ns_per_op": max(values)})
    check(summary == json.loads((folder / "summary.json").read_text()), (name, "every summary cell"))
    census = load_rows(folder / "0-u64-census.jsonl")
    structural = ["built", "after_reads", "after_churn", "before_split", "after_split", "after_split_reads"]
    queries = ["reserved", "before_split", "after_split"]
    expected_census = {(kind, n, mode, phase) for kind, phases_ in [("census", structural), ("query_census", queries)]
                       for n, mode, phase in itertools.product(sizes, maps, phases_)}
    observed = [(x["kind"], x["n"], x["map"], x["scenario"]) for x in census]
    check(set(observed) == expected_census and len(observed) == len(expected_census), (name, "census matrix"))
    keyed = dict(zip(observed, census))
    for row in census:
        if row["kind"] == "census":
            check(row["main_records"] + row["overflow_records"] == row["n"], (name, "census occupancy"))
        else:
            check(row["hit_found"] == row["queries_per_kind"] == row["n"] and row["miss_found"] == 0, (name, "query correctness"))
            costs = [row[f"{kind}_{region}_candidates"] for kind in ["hit", "miss"] for region in ["main", "spill"]]
            check(all(isinstance(v, int) and v >= 0 for v in costs), (name, "candidate counts"))
            check(costs[0] + costs[1] >= row["n"], (name, "hit candidates"))
    deltas, candidates = [], []
    for n, mode in itertools.product(sizes, maps):
        get = lambda phase: keyed[("census", n, mode, phase)]
        for before, after, label in [("built", "after_reads", "read"), ("after_split", "after_split_reads", "read")]:
            check(stats(get(before)) == stats(get(after)), (name, mode, n, "reads changed structural counters"))
        for before, after, phase in [("after_reads", "after_churn", "churn"), ("before_split", "after_split", "split")]:
            a, b = stats(get(before)), stats(get(after))
            delta = {key: b[key] - value for key, value in a.items() if b[key] != value}
            check(all(v >= 0 for v in delta.values()), (name, mode, n, "negative structural delta"))
            if phase == "split" and delta:
                check(delta.get("migration_native_hash_reads", 0) + delta.get("migration_projected_routes", 0) == n, (name, mode, n, "routing accounting"))
            if delta:
                deltas.append({"n": n, "map": mode, "phase": phase,
                               "before": before, "after": after, "delta": delta})
        for phase in ["after_split"]:
            row = keyed[("query_census", n, mode, phase)]
            candidates.append({key: value for key, value in row.items() if key not in {"kind", "key", "hit_found", "miss_found"}})
    receipt.update(timing_rows_verified=len(rows), census_rows_verified=len(census),
                   summary_cells_recomputed=len(summary), ordered_matrix_verified=True,
                   all_round_checksums_equal_across_controls=True,
                   structural_phase_deltas_nonzero=deltas, after_split_query_candidates=candidates,
                   selected_round_cells=[x for x in summary if x["n"] == 262144 and x["scenario"] in {"reserved_build", "churn", "split", "split_miss"}])
    return receipt


def audit_local():
    manifest, folder, receipt = binding("c3-local-three-bit", R3)
    with (folder / "timing.csv").open(newline="") as stream:
        rows = list(csv.DictReader(stream))
    expected = [(tiles, round_, mode, phase) for tiles in [128, 4096] for round_ in range(6)
                for mode in (["permutation3", "grouped40"] if round_ % 2 == 0 else ["grouped40", "permutation3"])
                for phase in ["build", "decode", "churn"]]
    check([(int(r["tiles"]), int(r["round"]), r["structure"], r["scenario"]) for r in rows] == expected, "local complete ordered matrix")
    factors = {"build": 1, "decode": 32, "churn": 2}
    units = {"build": "insert", "decode": "routed_record", "churn": "delete_insert_pair"}
    groups, checksums = {}, {}
    for row in rows:
        tiles, phase = int(row["tiles"]), row["scenario"]
        check(row["unit"] == units[phase] and int(row["operations"]) == 24 * tiles * factors[phase], "local units")
        value = float(row["ns_per_operation"])
        check(math.isfinite(value) and value > 0, "local timing")
        if phase != "decode":
            key = (tiles, phase)
            check(checksums.setdefault(key, int(row["checksum"])) == int(row["checksum"]), "local semantic checksum")
        groups.setdefault((tiles, row["structure"], phase), []).append(value)
    summary = [{"tiles": tiles, "native_records": 24 * tiles, "structure": mode,
                "scenario": phase, "unit": units[phase], "round_ns_per_operation": values,
                "median_ns_per_operation": statistics.median(values),
                "min_ns_per_operation": min(values), "max_ns_per_operation": max(values)}
               for (tiles, mode, phase), values in sorted(groups.items())]
    check(summary == json.loads((folder / "summary.json").read_text()), "local every summary cell")
    oracle = json.loads((folder / "oracle.json").read_text())
    check(oracle["status"] == "passed", "local oracle")
    receipt.update(timing_rows_verified=len(rows), summary_cells_recomputed=len(summary),
                   ordered_matrix_verified=True, all_round_cells=summary, oracle=oracle)
    return receipt


def main():
    c2 = audit_map("c2-native-split", R2, [16384, 262144, 1048576],
                   ["free_eager", "free_window", "pointer_window", "explicit_window", "swiss_node", "swiss_lean"],
                   6, 1048576, False)
    c3 = audit_map("c3-native-compiled", R3, [16384, 262144],
                   ["free_eager", "pointer_window", "pointer_compiled", "explicit_window", "swiss_lean"],
                   5, 262144, True)
    local = audit_local()
    result = {"status": "passed", "review_scope": "separate re-computation within the same agent team; no benchmark rerun",
              "reviewer": "/root/prior_art_controls",
              "authorship_disclosure": {
                  "audit_script_author": "/root/prior_art_controls",
                  "same_reviewer_contributed_to_measured_sources": [
                      "research/identity-projection-round5/prototype/src/bin/bench.rs",
                      "research/identity-projection-round5/measurement/runner.py"],
                  "same_reviewer_contributed_to_controls_and_prior_art_review": True,
                  "scope": "A separate calculation and artifact audit; not external review or authorship-independent validation of the harness."},
              "audit_script_sha256": file_digest(Path(__file__)),
              "campaigns": {"c2-native-split": c2, "c3-native-compiled": c3, "c3-local-three-bit": local},
              "limitations": ["No reconstruction of unarchived per-batch samples.",
                              "No individual-request service-latency samples or individual P95/P99/P99.9 tail claims; archived map quantiles describe batch averages only.",
                              "Source events are not PMU cache or coherence counters.",
                              "Native pointer addresses differ across independent runs.",
                              "Local decode includes address digests; its checksum is not cross-run invariant."]}
    target = REVIEW / "C3_MEASUREMENT_REVIEW.json"
    target.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"status": "passed", "timing_rows": 1386, "census_rows": 252,
                      "summary_cells": 246, "source_bindings": sum(len(c["source_sha256_verified_against_commit_and_checkout"]) for c in [c2, c3, local]),
                      "actual_binaries": 3, "receipt": str(target)}))


if __name__ == "__main__":
    main()
