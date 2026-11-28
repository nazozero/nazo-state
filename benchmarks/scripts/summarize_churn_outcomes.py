#!/usr/bin/env python3
"""Reconstruct live churn returns from the frozen v3 payload checksum.

This reads completed measurements only. It does not execute a benchmark, infer
expiration counts, validate all payload bytes, or estimate unsampled outcomes.
"""

import argparse
import csv
import hashlib
import itertools
import json
from pathlib import Path
import statistics


ROOT = Path(__file__).resolve().parents[2]
ENGINES = ("nazo", "kevy", "valkey")
U64_MAX = (1 << 64) - 1
LIVE_CHECKSUM = 64 + ord("x") + ord("x")
SOURCE_PATHS = (
    "benchmarks/src/backend.rs",
    "benchmarks/src/runner.rs",
    "benchmarks/src/main.rs",
    "benchmarks/src/bin/soak.rs",
)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def decompose(row, filename, ordinal, phase):
    config, measured = row["config"], row["measurement"]
    expected = {
        "workload": "churn", "mode": "memory", "keys": 65536,
        "payload": 64, "ttl_ms": 20, "maintenance_ms": 100,
        "pipeline": 1, "hot": False, "target_rate": None,
    }
    require(row["harness_version"] == 3, f"{filename}:{ordinal}: expected harness v3")
    require(config["engine"] in ENGINES, f"{filename}:{ordinal}: unexpected engine")
    for key, value in expected.items():
        require(config[key] == value, f"{filename}:{ordinal}: unexpected {key}")
    require(measured["errors"] == 0 and measured["invariant_ok"] is True,
            f"{filename}:{ordinal}: operation failure")
    pairs, checksum = measured["successful_operations"], measured["checksum"]
    require(type(pairs) is int and type(checksum) is int and pairs > 0,
            f"{filename}:{ordinal}: invalid integer counters")
    require(measured["attempted_operations"] == pairs,
            f"{filename}:{ordinal}: attempted and successful counts differ")
    require(LIVE_CHECKSUM * pairs <= U64_MAX,
            f"{filename}:{ordinal}: cannot rule out wrapping accumulation")
    require(0 <= checksum <= LIVE_CHECKSUM * pairs and checksum % LIVE_CHECKSUM == 0,
            f"{filename}:{ordinal}: checksum is inconsistent with known payload")
    live = checksum // LIVE_CHECKSUM
    return {
        "input": filename, "input_line": ordinal, "phase": phase,
        "engine": config["engine"], "workers": config["threads"],
        "round": row.get("study_round"), "window": row.get("window"),
        "successful_pairs": pairs, "checksum": checksum,
        "maximum_possible_checksum": pairs * LIVE_CHECKSUM,
        "live_returns": live, "none_returns": pairs - live,
        "live_percent": 100 * live / pairs,
        "none_percent": 100 * (pairs - live) / pairs,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--results", type=Path, default=ROOT / "benchmarks/results")
    parser.add_argument("--output-dir", type=Path)
    args = parser.parse_args()
    output = args.output_dir or args.results
    freeze = json.loads((args.results / "full-study-freeze.json").read_text())
    source_hashes = {path: sha(ROOT / path) for path in SOURCE_PATHS}
    for path, digest in source_hashes.items():
        require(digest == freeze["source_files_sha256"][path],
                f"source proof no longer matches the frozen measurement: {path}")
    inputs = ["core.jsonl", *(f"soak-{engine}.jsonl" for engine in ENGINES)]
    rows = []
    for filename in inputs:
        raw = [json.loads(line) for line in (args.results / filename).read_text().splitlines()]
        if filename == "core.jsonl":
            selected = [(i, row) for i, row in enumerate(raw, 1)
                        if row["config"]["workload"] == "churn"]
            expected = set(itertools.product(ENGINES, (1, 2, 4, 8), (0, 1, 2)))
            actual = {(r["config"]["engine"], r["config"]["threads"], r["study_round"])
                      for _, r in selected}
            require(len(selected) == len(expected) and actual == expected,
                    "core churn coverage must be 3 engines x 4 worker counts x 3 rounds")
            require(all(r["study_phase"] == "core" for _, r in selected), "wrong core phase")
            rows.extend(decompose(row, filename, i, "core") for i, row in selected)
        else:
            engine = filename.removeprefix("soak-").removesuffix(".jsonl")
            require(len(raw) == 10 and [r["window"] for r in raw] == list(range(10)),
                    f"{filename}: expected ten ordered retained windows")
            for i, row in enumerate(raw, 1):
                require(row["kind"] == "retained_engine_window"
                        and row["config"]["engine"] == engine
                        and row["config"]["threads"] == 8
                        and row["config"]["seconds"] == 30
                        and row["measurement"]["elapsed_seconds"] >= 30,
                        f"{filename}:{i}: unexpected retained-window configuration")
                rows.append(decompose(row, filename, i, "retained-local"))
    core = []
    for engine, workers in itertools.product(ENGINES, (1, 2, 4, 8)):
        group = sorted((r for r in rows if r["phase"] == "core"
                        and r["engine"] == engine and r["workers"] == workers),
                       key=lambda r: r["round"])
        percentages = [r["live_percent"] for r in group]
        core.append({"engine": engine, "workers": workers,
                     "live_percent_by_round": percentages,
                     "median_live_percent": statistics.median(percentages),
                     "min_live_percent": min(percentages), "max_live_percent": max(percentages)})
    retained = []
    for engine in ENGINES:
        group = [r for r in rows if r["phase"] == "retained-local" and r["engine"] == engine]
        pairs = sum(r["successful_pairs"] for r in group)
        live = sum(r["live_returns"] for r in group)
        retained.append({"engine": engine, "windows": len(group), "successful_pairs": pairs,
                         "live_returns": live, "none_returns": pairs - live,
                         "weighted_live_percent": 100 * live / pairs,
                         "weighted_none_percent": 100 * (pairs - live) / pairs,
                         "min_window_live_percent": min(r["live_percent"] for r in group),
                         "max_window_live_percent": max(r["live_percent"] for r in group)})
    result = {
        "valid": True, "row_count": len(rows), "live_checksum": LIVE_CHECKSUM,
        "u64_max": U64_MAX,
        "maximum_possible_row_checksum": max(r["maximum_possible_checksum"] for r in rows),
        "method": "live = checksum / 304; None = successful pairs - live",
        "scope": "all 36 v3 core churn rows and 30 local retained-state windows; no CI pooling",
        "input_sha256": {name: sha(args.results / name) for name in inputs},
        "measurement_source_sha256": source_hashes,
        "core": core, "retained_local": retained, "rows": rows,
    }
    output.mkdir(parents=True, exist_ok=True)
    (output / "churn-outcomes.json").write_text(json.dumps(result, indent=2) + "\n")
    with (output / "churn-outcomes.csv").open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)
    text = [
        "# Live returns in the fixed-TTL churn workload", "",
        "Post hoc reconstruction from **36 completed v3 core records and 30 local retained-state windows**. "
        "No source, input trace, clock or benchmark binary was changed, and no new measurements were run.", "",
        "## Derivation and checks", "",
        "Both entry points construct the fixed `vec![b'x'; 64]` payload. All three churn backends "
        "add `inspect` of the GETDEL/remove return only: length plus first and last byte is "
        "`64 + 120 + 120 = 304` for a live value, and an absent value contributes zero. "
        "The subsequent TTL SET adds no checksum. `runner.rs` accumulates every successful "
        "operation, independently of random latency sampling. Warm-up uses separate counters.", "",
        "The generator checks the four source hashes against the frozen study, exact scenario/window "
        "coverage, zero operation errors, attempted/successful equality, checksum divisibility and "
        "`0 <= checksum <= 304 * operations <= u64::MAX`. Since every contribution is nonnegative "
        "and at most 304, this bounds both worker sums and their merged sum; wrapping addition "
        "cannot have occurred in these rows.", "",
        f"The largest possible per-row checksum is **{result['maximum_possible_row_checksum']:,}**, "
        f"below **{U64_MAX:,}**. Exact counts and input/source hashes are in "
        "[churn-outcomes.json](churn-outcomes.json); every decomposed record is also in "
        "[churn-outcomes.csv](churn-outcomes.csv).", "",
        "`live_returns = checksum / 304`; `None_returns = successful_operations - live_returns`.", "",
        "## Core: independent fresh-run repetitions", "",
        "| Engine | Workers | Live % round 0 | Live % round 1 | Live % round 2 | Median live % [min, max] |",
        "| --- | ---: | ---: | ---: | ---: | ---: |",
    ]
    for item in core:
        p = item["live_percent_by_round"]
        text.append(f"| {item['engine']} | {item['workers']} | {p[0]:.6f} | {p[1]:.6f} | {p[2]:.6f} | "
                    f"{item['median_live_percent']:.6f} [{min(p):.6f}, {max(p):.6f}] |")
    text += ["", "## Local retained-instance observations", "",
             "Each engine retains one instance across ten 30-second windows. The whole-run "
             "percentage weights by successful operation count; it is not the average of window "
             "percentages, and the windows are not independent repetitions.", "",
             "| Engine | Successful pairs | Live returns | None returns | Weighted live % | Window live % min–max |",
             "| --- | ---: | ---: | ---: | ---: | ---: |"]
    for item in retained:
        text.append(f"| {item['engine']} | {item['successful_pairs']:,} | {item['live_returns']:,} | "
                    f"{item['none_returns']:,} | {item['weighted_live_percent']:.6f} | "
                    f"{item['min_window_live_percent']:.6f}–{item['max_window_live_percent']:.6f} |")
    text += ["", "## Interpretation", "",
             "The fixed key distribution, TTL and logical GETDEL→SET sequence do not hold the "
             "actual live/missing branch mix constant. Closed-loop throughput changes wall-clock "
             "key revisit intervals; concurrent interleavings and pauses also change the outcomes. "
             "These are complete fixed-TTL workload results, not matched-hit-ratio microbenchmarks "
             "or isolated expiry-algorithm speedups.", "",
             "A live return means the removal found a live value at that operation's linearization "
             "point. None can reflect expiry, earlier maintenance removal, or temporary absence "
             "while another worker is between GETDEL and SET. This checksum cannot distinguish "
             "those causes, count expirations or determine a physical fsync count. The pair is "
             "not a transaction.", "",
             "The checksum covers length and two boundary bytes, not complete payload integrity. "
             "This decomposition relies on the known constant benchmark payload and source behavior; "
             "it is not a separate proof that every byte was correct.", "",
             "## Reproduce", "", "```sh", "python3 benchmarks/scripts/summarize_churn_outcomes.py", "```", ""]
    (output / "churn-outcomes.md").write_text("\n".join(text))
    print(f"Validated and decomposed {len(rows)} complete churn records")


if __name__ == "__main__":
    main()
