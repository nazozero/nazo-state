#!/usr/bin/env python3
"""Read-only reconstruction of logical census populations and routing deltas."""
import hashlib
import json
from pathlib import Path
import subprocess
from collections import Counter

from audit_measurement import ROOT, REPO, RawRuns, demand, mix, sha


def main():
    directory = ROOT / "results/c1-census"
    manifest = json.loads((directory / "manifest.json").read_text())
    demand(manifest["accepted"] is True, "census not accepted")
    for name, expected in manifest["source_sha256"].items():
        committed = subprocess.check_output(["git", "show", f"{manifest['source_commit']}:{name}"], cwd=REPO)
        demand(hashlib.sha256(committed).hexdigest() == expected == sha(REPO / name), "census source mismatch")
    binary = REPO / manifest["commands"][0][3]
    demand(sha(binary) == manifest["binary_sha256"], "actual census binary mismatch")
    raw_path = directory / "raw.jsonl"
    demand(sha(raw_path) == manifest["raw_sha256"], "census raw hash mismatch")
    rows = [json.loads(line) for line in raw_path.read_text().splitlines() if line.strip()]
    phases = ["reserved", "reserve2", "reserve4", "after_remove_half", "half_shrink", "grow", "collision512", "collision_one_survivor"]
    demand([(r["mode"], r["scenario"]) for r in rows] == [(m, p) for m in range(4) for p in phases], "census matrix/order mismatch")
    demand(len(rows) == manifest["rows"] == 32, "census row count mismatch")
    indexed = {(r["mode"], r["scenario"]): r for r in rows}
    n = indexed[0, "reserved"]["requested_n"]
    hashes = [mix(0x9e3779b97f4a7c15 ^ mix(i)) for i in range(n)]
    distributions = {}
    for phase in phases[:6]:
        sample = indexed[0, phase]
        active = hashes[n // 2:] if phase in {"after_remove_half", "half_shrink"} else hashes
        buckets = Counter(h & ((1 << sample["current_bits"]) - 1) for h in active)
        main = sum(min(count, 16) for count in buckets.values())
        counts = Counter((h >> sample["origin_bits"]) & 15 for h in active)
        distributions[phase] = (main, len(active) - main, [counts[i] for i in range(16)])
    for row in rows:
        mode, phase = row["mode"], row["scenario"]
        demand(row["main_nodes"] + row["spill_nodes"] == row["len"], "main/spill count mismatch")
        demand(sum(row["color_counts"]) == row["len"], "color count mismatch")
        demand(row["raw_slab_bytes"] == row["slab_count"] * 512 * row["stride"], "slab byte mismatch")
        demand(row["directory_bytes"] == 192 * (1 << row["current_bits"]), "directory byte mismatch")
        if phase in distributions:
            main, spill, colors = distributions[phase]
            demand((row["main_nodes"], row["spill_nodes"]) == (main, spill), "independent hash occupancy mismatch")
            demand(row["requested_n"] == n, "requested population mismatch")
            if mode < 3:
                demand(row["color_counts"] == colors, "independent hash-color population mismatch")
        elif phase == "collision512":
            demand((row["main_nodes"], row["spill_nodes"]) == (16, 496), "full-collision population mismatch")
            demand(row["slab_count"] == (1 if mode == 3 else 16), "full-collision fragmentation mismatch")
        else:
            prior = indexed[mode, "collision512"]
            demand(row["len"] == 1 and row["slab_count"] == prior["slab_count"], "one-survivor retention mismatch")
    delta_checks = []
    for mode in range(4):
        for before, after in [("reserved", "reserve2"), ("reserve2", "reserve4")]:
            a, b = indexed[mode, before], indexed[mode, after]
            projected = b["projected_routes"] - a["projected_routes"]
            native = b["native_hash_routes"] - a["native_hash_routes"]
            demand(projected == (a["main_nodes"] if mode < 2 else 0), "projected split delta mismatch")
            demand(native == (a["spill_nodes"] if mode < 2 else a["len"]), "native split delta mismatch")
            demand(b["source_index_routes"] == a["source_index_routes"], "unexpected source-index growth route")
            delta_checks.append({"mode": mode, "event": after, "projected": projected, "native": native})
        a, b = indexed[mode, "after_remove_half"], indexed[mode, "half_shrink"]
        demand(b["source_index_routes"] - a["source_index_routes"] == a["main_nodes"], "shrink source-index route count mismatch")
        demand(b["native_hash_routes"] - a["native_hash_routes"] == a["spill_nodes"], "shrink spill route count mismatch")
        demand(b["projected_routes"] == a["projected_routes"], "unexpected projected shrink route")
        grown = indexed[mode, "grow"]
        total = 12 * ((1 << grown["current_bits"]) - 1)
        demand(grown["projected_routes"] + grown["native_hash_routes"] == total, "growth threshold sum mismatch")
        demand(grown["projected_routes"] == (180 if mode < 2 else 0), "four-level growth window mismatch")
    timing_dir = ROOT / "results/c1-minimum-cost"
    timing = json.loads((timing_dir / "manifest.json").read_text())
    storage = RawRuns(timing_dir, timing["runs"])
    names = {"color_address": 0, "color_explicit": 1, "color_eager": 2, "uniform_eager": 3}
    phase_map = {"reserved_build": "reserved", "reserve2": "reserve2", "reserve4": "reserve4", "remove_half": "after_remove_half", "shrink": "half_shrink", "grow": "grow"}
    matched = 0
    for run in timing["runs"]:
        context = run["context"]
        if context["map"] not in names or context["n"] != n:
            continue
        mode = names[context["map"]]
        for line in storage.read(run["stdout"]).decode().splitlines():
            row = json.loads(line)
            if row["scenario"] not in phase_map:
                continue
            reference = indexed[mode, phase_map[row["scenario"]]]
            for field in ["len", "directory_bytes", "slab_count", "stride", "color_counts"]:
                demand(row[field] == reference[field], f"timing/census {field} differs")
            demand(row["arena_bytes"] == reference["raw_slab_bytes"], "timing/census allocation differs")
            matched += 1
    demand(matched == 4 * 6 * 10, "timing/census comparison coverage mismatch")
    receipt = {
        "accepted": True, "rows_checked": len(rows), "source_files_checked": len(manifest["source_sha256"]),
        "source_commit": manifest["source_commit"], "binary_sha256": manifest["binary_sha256"],
        "raw_sha256": manifest["raw_sha256"], "split_deltas": delta_checks,
        "independent_hash_population_reconstruction": True,
        "timing_state_snapshots_matched": matched,
        "growth_total_routes": 393204, "growth_projected_routes": 180,
        "colored_collision512_slabs": 16, "uniform_collision512_slabs": 1,
        "scope": "Logical routes, exact layout populations and requested bytes; not physical cache or retired-instruction events.",
        "auditor_source_sha256": sha(Path(__file__)),
    }
    (ROOT / "review/CENSUS_AUDIT.json").write_text(json.dumps(receipt, indent=2, sort_keys=True) + "\n")
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
