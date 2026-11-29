#!/usr/bin/env python3
"""Independent, offline audit of the ONE retained screen; never invokes a benchmark.

Publish this source before running. Inputs are immutable. The output is exclusive-
created, or --stdout can be used for review without overwriting any evidence.
No imports of the producer, no solver, no Rust compilation, no new timing data.
"""
from __future__ import annotations

import argparse
import base64
from collections import Counter, defaultdict
import hashlib
import itertools
import json
import math
from pathlib import Path
import platform
import random
import statistics
import subprocess
import sys
import zlib

ROOT = Path(__file__).resolve().parent.parent
REPO = ROOT.parent.parent
MASK = (1 << 64) - 1
SOURCE = "3f6ebc0462f7226d4aa4c60ae2fca5e7c7d98e3b"
INPUTS = ("build-screen.json", "screen.manifest.json", "screen.jsonl", "screen.samples.jsonl")
VARIANTS = ("direct", "eager", "pair", "lazy8", "lazy64", "nazo")
SHAPES = ((2, 1), (3, 1), (4, 2))
RATIOS = (100, 95, 50, 0)
GROUPS = (
    ((0, 1, 2), (0, 4, 5), (1, 3, 5), (2, 3, 4)),
    ((0, 1, 3), (0, 2, 4), (1, 4, 5), (2, 3, 5)),
    ((0, 1, 4), (0, 3, 5), (1, 2, 3), (2, 4, 5)),
    ((0, 1, 5), (0, 2, 3), (1, 2, 4), (3, 4, 5)),
    ((0, 2, 5), (0, 3, 4)),
    ((1, 2, 5), (1, 3, 4)),
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def rotate(value, amount):
    amount %= 64
    return ((value << amount) | (value >> ((64 - amount) % 64))) & MASK


def samples(record):
    """Decode canonical unsigned LEB128 independently of run_screen.py."""
    require(record["codec"] == "delta-index-ns-uvarint-zlib-base64-v1", "sample codec")
    raw = zlib.decompress(base64.b64decode(record["payload"], validate=True))
    require(sha(raw) == record["uncompressed_sha256"], "sample SHA256")
    cursor = 0
    values = []
    while cursor < len(raw):
        start = cursor
        shift, value = 0, 0
        while True:
            require(cursor < len(raw), "truncated varint")
            byte = raw[cursor]
            cursor += 1
            value += (byte % 128) * (1 << shift)
            if byte < 128:
                require(cursor == start + 1 or byte != 0, "noncanonical varint")
                break
            shift += 7
            require(shift <= 63, "varint exceeds u64")
        require(value <= MASK, "varint exceeds u64")
        values.append(value)
    require(len(values) == 2 * record["count"], "sample pair count")
    indices = list(itertools.accumulate(values[::2]))
    require(all(a < b for a, b in zip(indices, indices[1:])), "sample index ordering")
    return list(zip(indices, values[1::2]))


def plan(count, seed):
    # Compute each independent stratum directly from its ordinal, not mutable state.
    result = []
    for block, base in enumerate(range(0, count, 32), 1):
        z = (seed + block * 0x9E3779B97F4A7C15) & MASK
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK
        z ^= z >> 31
        result.append(base + z % min(32, count - base))
    return result


def quantiles(values):
    ordered = sorted(values)
    names = ("p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns")
    if not ordered:
        return {"count": 0, **dict.fromkeys(names)}
    # Integer nearest-rank definition; no floating-point quantile interpolation.
    ratios = ((1, 2), (19, 20), (99, 100), (999, 1000), (1, 1))
    return {"count": len(ordered), **{
        name: ordered[-(-len(ordered) * numerator // denominator) - 1]
        for name, (numerator, denominator) in zip(names, ratios)
    }}


def combinatorial_shape(k, d):
    # Enumerate subsets via combinations, not the producer's mask filter/Lucas loop.
    subsets = sorted(itertools.combinations(range(2 * k), k),
                     key=lambda subset: sum(1 << v for v in subset))
    data_sets = [frozenset(s) for s in subsets]
    hints = [frozenset(s) for size in range(d + 1)
             for s in itertools.combinations(range(2 * k), size)]
    n = math.comb(2 * k, k)
    h = sum(math.comb(2 * k, i) for i in range(d + 1))
    f = sum(math.comb(k, i) for i in range(d + 1))
    far = sum(math.comb(k, j) ** 2 for j in range(d + 1, k + 1)
              if math.comb(j - 1, d) % 2)
    for subset in data_sets:
        require(sum(not subset & u for u in hints) == f, "update fanout")
        require(sum(u <= subset for u in hints) == f, "hint query fanout")
        require(sum(len(subset - t) > d and math.comb(len(subset - t) - 1, d) % 2
                    for t in data_sets) == far, "far query fanout")
    group_sizes = None
    if (k, d) == (3, 1):
        ownership = {}
        for group in GROUPS:
            for a in group:
                require(a not in ownership, "duplicate group member")
                ownership[a] = len(group)
                require(all(a == b or len(set(a) - set(b)) > d for b in group), "illegal group")
        require(set(ownership) == set(subsets), "group completeness")
        group_sizes = [ownership[s] for s in subsets]
    return {"slots": n, "hints": h, "update_hint_words": f,
            "query_hint_words": f, "query_raw_words": far,
            "query_total_words": f + far, "group_sizes": group_sizes,
            "initial_eager_hint_xors": n * f,
            "shape_mask_popcounts": 2 * (1 << (2 * k)),
            "shape_support_membership_tests": 2 * n * h + n * n,
            "shape_stored_support_indices": n * (2 * f + far)}


def reconstruct(k, d, read_pct, repetition, count, shape):
    seed = 0x26C01129 + repetition * 4099 + k * 131 + d * 17 + read_pct
    sampling_seed = seed ^ 0xA0761D6478BD642F
    selected = plan(count, sampling_seed)
    selected_set = set(selected)
    state = seed
    values = [((i + 1) * 0xD6E8FEB86659FD93) & MASK for i in range(shape["slots"])]
    digest = 0
    writes, reads, zero_deltas, group_reads = 0, 0, 0, 0
    sampled_kinds = {}
    stats = {limit: {"scans": 0, "sampled_flushes": 0} for limit in (8, 64)}
    for index in range(count):
        state = (state ^ ((state << 13) & MASK))
        state = state ^ (state >> 7)
        state = state ^ ((state << 17) & MASK)
        slot = (state >> 8) % shape["slots"]
        write = state % 100 >= read_pct
        if index in selected_set:
            sampled_kinds[index] = write
        if write:
            delta = rotate(state, 21)
            zero_deltas += delta == 0
            for limit, stat in stats.items():
                # The (limit+1)th write flushes, then every limit writes thereafter.
                if writes != 0 and writes % limit == 0 and index in selected_set:
                    stat["sampled_flushes"] += 1
            writes += 1
            values[slot] ^= delta
        else:
            reads += 1
            for limit, stat in stats.items():
                stat["scans"] += 0 if writes == 0 else 1 + (writes - 1) % limit
            if shape["group_sizes"]:
                group_reads += shape["group_sizes"][slot]
            digest = (digest * 0x9E3779B97F4A7C15 + rotate(values[slot], slot)) & MASK
    final_digest = 0
    for slot, value in enumerate(values):
        final_digest = (final_digest * 0x9E3779B97F4A7C15 + rotate(value, slot)) & MASK
    for limit, stat in stats.items():
        stat["active_flushes"] = max(0, (writes - 1) // limit)
        stat["final_pending"] = 0 if writes == 0 else 1 + (writes - 1) % limit
        require(limit * stat["active_flushes"] + stat["final_pending"] == writes, "drain balance")
    return {"seed": seed, "sampling_seed": f"{sampling_seed:016x}",
            "reads": reads, "writes": writes, "zero_deltas": zero_deltas,
            "read_digest": f"{digest:016x}", "final_digest": f"{final_digest:016x}",
            "final_values_sha256_le_u64": sha(b"".join(v.to_bytes(8, "little") for v in values)),
            "group_query_words": group_reads, "lazy": stats,
            "sampled_kinds": sampled_kinds, "selected": selected}


def middle(values):
    require(len(values) == 3, "exactly three retained repetitions")
    return {"median": statistics.median(values), "min": min(values), "max": max(values)}


def model_row(row, model, shape):
    variant = row["variant"]
    rir = variant in ("eager", "lazy8", "lazy64")
    writes, reads = model["writes"], model["reads"]
    limit = {"lazy8": 8, "lazy64": 64}.get(variant)
    lazy = model["lazy"].get(limit)
    hints = writes * shape["update_hint_words"] if rir else (
        writes if variant in ("pair", "group") else (0 if variant == "direct" else None))
    require(row["hint_updates_including_drain_model_count"] == hints, "total hint updates")
    require(row["pending_entries_examined_model_count"] == (lazy["scans"] if lazy else 0), "pending scans")
    require(row["active_flushes_model_count"] == (lazy["active_flushes"] if lazy else 0), "active flushes")
    require(row["sampled_flushes_model_count"] == (lazy["sampled_flushes"] if lazy else 0), "sampled flushes")
    shape_time = row["harness_shape_ns"]
    # Group's constructor reads Shape even though the final group object does not.
    support_setup = shape_time if rir or variant == "group" else 0
    final_hint_rmw = lazy["final_pending"] * shape["update_hint_words"] if lazy else 0
    query_words = (reads * shape["query_total_words"] if rir else
                   reads * 2 if variant == "pair" else
                   model["group_query_words"] if variant == "group" else
                   reads if variant == "direct" else None)
    return {
        "position": row["position"],
        "initial_hint_xors": shape["initial_eager_hint_xors"] if rir else
            shape["slots"] // 2 if variant == "pair" else shape["slots"] if variant == "group" else
            0 if variant == "direct" else None,
        "active_hint_rmw": None if hints is None else hints - final_hint_rmw,
        "final_drain_hint_rmw": final_hint_rmw if hints is not None else None,
        "query_value_words_excluding_lazy_log": query_words,
        "query_support_index_reads": query_words if rir else
            model["group_query_words"] + reads if variant == "group" else 0 if variant in ("direct", "pair") else None,
        "raw_update_rmw": writes if variant != "nazo" else None,
        "update_support_index_reads_including_drain": hints if rir else
            writes if variant == "group" else 0 if variant in ("direct", "pair") else None,
        "lazy_log_append_entries": writes if lazy else 0,
        "lazy_log_entries_applied_including_drain": writes if lazy else 0,
        "lazy_log_entries_examined": lazy["scans"] if lazy else 0,
        "lazy_coefficient_evaluations": lazy["scans"] if lazy else 0,
        "final_pending_entries": lazy["final_pending"] if lazy else 0,
        "primary_ns": row["active_and_drain_ns"],
        "required_support_preparation_ns": support_setup,
        "required_measured_subtotal_ns": support_setup + row["constructor_ns"] + row["active_and_drain_ns"],
        "all_executed_measured_subtotal_ns": shape_time + row["constructor_ns"] + row["active_and_drain_ns"],
        "destruction_ns": None,
        "full_lifecycle_ns": None,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stdout", action="store_true")
    parser.add_argument("--output", type=Path, default=ROOT / "evidence/numerical-validation.json")
    args = parser.parse_args()
    require(args.stdout or not args.output.exists(), "refusing to overwrite validation evidence")
    blobs = {name: (ROOT / "evidence" / name).read_bytes() for name in INPUTS}
    build, manifest = (json.loads(blobs[name]) for name in INPUTS[:2])
    rows = [json.loads(line) for line in blobs["screen.jsonl"].splitlines()]
    sidecars = [json.loads(line) for line in blobs["screen.samples.jsonl"].splitlines()]
    require(build["source_commit"] == manifest["source_commit"] == SOURCE, "source provenance")
    require(build["status"] == "built" and build["exit_code"] == 0, "build status")
    require(manifest["build_manifest_sha256"] == sha(blobs["build-screen.json"]), "build manifest hash")
    for key, build_key in (("binary_sha256", "binary_sha256"), ("rustc", "rustc"),
                           ("build_command", "command"), ("RUSTFLAGS", "RUSTFLAGS")):
        require(manifest[key] == build[build_key], "manifest/build " + key)
    require("release: 1.100.0\n" in build["rustc"] and
            "commit-hash: 0ef1bc386059596dada8fb65b50425aab2ea637a\n" in build["rustc"], "exact compiler identity")
    require(build["RUSTFLAGS"] == "-C target-cpu=native" and build["build_environment"] == {}, "build overrides")
    source_checks = []
    for path, expected in build["source_sha256"].items():
        original = subprocess.check_output(["git", "show", f"{SOURCE}:{path}"], cwd=REPO)
        require(sha(original) == expected, "frozen source " + path)
        source_checks.append(path)
    require(b'edition = "2024"' in subprocess.check_output(
        ["git", "show", f"{SOURCE}:research/round2-complexity/prototype/Cargo.toml"], cwd=REPO), "edition")
    require(manifest["status"] == "complete" and manifest["complete_rows"] == 228, "complete manifest")
    require(manifest["rounds"] == 3 and manifest["operations"] == 131072, "declared matrix size")
    require(manifest["order_seed"] == 20261129, "job order seed")
    jobs = [(rep, k, d, ratio, variant) for rep in range(3) for k, d in SHAPES
            for ratio in RATIOS for variant in VARIANTS + (("group",) if (k, d) == (3, 1) else ())]
    random.Random(20261129).shuffle(jobs)
    require([list(job) for job in jobs] == manifest["jobs"], "complete deterministic job order")
    require(len(rows) == len(sidecars) == len(jobs) == 228, "evidence row count")
    require([r["position"] for r in rows] == list(range(228)), "row positions")
    require([r["position"] for r in sidecars] == list(range(228)), "sidecar positions")
    shapes = {(k, d): combinatorial_shape(k, d) for k, d in SHAPES}
    grouped = defaultdict(list)
    for row in rows:
        grouped[row["k"], row["d"], row["read_pct"], row["repetition"]].append(row)
    sample_count = quantile_values = distributions = null_quantile_values = 0
    derived, traces = [], []
    for (k, d, ratio, rep), case_rows in sorted(grouped.items()):
        shape = shapes[k, d]
        model = reconstruct(k, d, ratio, rep, manifest["operations"], shape)
        traces.append({"k": k, "d": d, "read_pct": ratio, "repetition": rep,
                       **{key: value for key, value in model.items()
                          if key not in ("selected", "sampled_kinds")}})
        for row in case_rows:
            position = row["position"]
            require((row["repetition"], k, d, ratio, row["variant"]) == jobs[position], "row/job identity")
            expected_command = ["taskset", "-c", str(manifest["cpu"]), row["command"][3],
                                row["variant"], str(k), str(d), str(ratio), "131072", str(model["seed"]), "exploratory"]
            require(row["command"] == expected_command and row["command"][3].endswith("/prototype/target/release/screen"), "child command")
            require(row["exit_code"] == 0 and not row["stderr"] and "failure" not in row, "child success")
            require(row["schema"] == 1 and row["classification"] == "exploratory_shared_host", "row scope")
            require(row["formal_hardware_admission"] is False and manifest["formal_hardware_admission"] is False, "formal admission")
            require(all(row[key] is None for key in ("pmu_cycles", "pmu_instructions", "pmu_cache_misses")), "missing PMU remains null")
            require(row["slots"] == shape["slots"] and row["operations"] == manifest["operations"], "shape/count")
            for key in ("seed", "reads", "writes", "read_digest", "final_digest", "sampling_seed"):
                require(row[key] == model[key], f"position {position}: reconstructed {key}")
            require(row["all_final_slots_checked"] is True, "retained final-check assertion")
            require(row["sampling_rule"] == "one_splitmix_offset_per_32", "sampling rule")
            require(row["raw_samples_file"] == "screen.samples.jsonl" and row["raw_samples_position"] == position, "sample linkage")
            decoded = samples(sidecars[position])
            require([index for index, _ in decoded] == model["selected"], "all 4096 sample positions")
            read_ns = [ns for index, ns in decoded if not model["sampled_kinds"][index]]
            write_ns = [ns for index, ns in decoded if model["sampled_kinds"][index]]
            for label, ns in (("read_latency", read_ns), ("write_latency", write_ns)):
                require(row[label] == quantiles(ns), f"position {position}: {label} quantiles/count")
                distributions += 1
                quantile_values += 5 if ns else 0
                null_quantile_values += 0 if ns else 5
            sample_count += len(decoded)
            for key in ("active_ns", "drain_ns", "constructor_ns", "harness_shape_ns", "child_wall_ns"):
                require(type(row[key]) is int and row[key] >= 0, "duration integer " + key)
            require(row["active_ns"] > 0 and row["active_and_drain_ns"] == row["active_ns"] + row["drain_ns"], "inclusive denominator")
            require(row["child_wall_ns"] >= row["active_and_drain_ns"] + row["constructor_ns"] + row["harness_shape_ns"], "child envelope")
            for key in ("child_user_seconds", "child_system_seconds"):
                require(type(row[key]) in (int, float) and math.isfinite(row[key]) and row[key] >= 0,
                        "nonnegative whole-child CPU " + key)
            for key in ("child_minor_faults", "child_major_faults", "child_voluntary_context_switches", "child_involuntary_context_switches"):
                require(type(row[key]) is int and row[key] >= 0, "whole-child counter " + key)
            require(row["trace_capacity_bytes"] == row["operations"] * 24 and row["sampling_plan_capacity_bytes"] == row["operations"], "harness capacity")
            require((row["store_capacity_bytes"] is None) == (row["variant"] == "nazo"), "capacity availability")
            require((row["shape_capacity_bytes"] > 0) == (row["variant"] in ("eager", "lazy8", "lazy64")), "runtime support capacity")
            if row["store_capacity_bytes"] is not None:
                require(row["store_capacity_bytes"] >= row["slots"] * 8, "payload capacity minimum")
            derived.append(model_row(row, model, shape))
        print(f"verified trace k={k},d={d},read={ratio},rep={rep}: {len(case_rows)} rows", file=sys.stderr, flush=True)
    require(sample_count == 933888, "total retained samples")
    require(manifest["all_cross_backend_checksums_match"] is True, "cross-backend manifest status")
    derived.sort(key=lambda row: row["position"])
    summaries = []
    for k, d in SHAPES:
        for ratio in RATIOS:
            for variant in VARIANTS + (("group",) if (k, d) == (3, 1) else ()):
                subset = sorted((row for row in rows if (row["k"], row["d"], row["read_pct"], row["variant"]) == (k, d, ratio, variant)), key=lambda r: r["repetition"])
                facts = [derived[row["position"]] for row in subset]
                item = {"k": k, "d": d, "read_pct": ratio, "variant": variant,
                        "positions_by_repetition": [row["position"] for row in subset]}
                for key in ("active_ns", "drain_ns", "constructor_ns", "harness_shape_ns", "child_wall_ns",
                            "child_user_seconds", "child_system_seconds"):
                    item[key] = middle([row[key] for row in subset])
                item["entire_child_cpu_seconds"] = middle([
                    row["child_user_seconds"] + row["child_system_seconds"] for row in subset])
                for key in ("primary_ns", "required_support_preparation_ns", "required_measured_subtotal_ns", "all_executed_measured_subtotal_ns"):
                    item[key] = middle([row[key] for row in facts])
                item["primary_mops_s"] = middle([131072 * 1000 / row["primary_ns"] for row in facts])
                item["required_subtotal_mops_s"] = middle([131072 * 1000 / row["required_measured_subtotal_ns"] for row in facts])
                item["all_executed_subtotal_mops_s"] = middle([131072 * 1000 / row["all_executed_measured_subtotal_ns"] for row in facts])
                for key in ("store_capacity_bytes", "shape_capacity_bytes"):
                    item[key] = sorted(set(row[key] for row in subset))
                for label in ("read_latency", "write_latency"):
                    item[label + "_median_of_run_quantiles"] = {
                        key: None if subset[0][label][key] is None else
                            statistics.median([row[label][key] for row in subset])
                        for key in ("count", "p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns")}
                summaries.append(item)
    output = {
        "schema": 1, "status": "pass_with_accounting_limits",
        "validator_sha256": sha(Path(__file__).read_bytes()),
        "validator_source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=REPO, text=True).strip(),
        "python": platform.python_version(), "measurement_source_commit": SOURCE,
        "inputs_sha256": {name: sha(data) for name, data in blobs.items()},
        "checked_source_paths": source_checks,
        "verified_rows": len(rows), "unique_reconstructed_traces": len(traces),
        "reconstructed_unique_operations": len(traces) * 131072,
        "retained_run_operations": len(rows) * 131072,
        "verified_raw_latency_samples": sample_count,
        "verified_read_write_distributions": distributions,
        "verified_nonnull_quantile_values": quantile_values,
        "verified_null_quantile_values": null_quantile_values,
        "all_reconstructed_digests_match": True, "all_model_counts_match": True,
        "new_benchmark_runs": 0, "formal_hardware_admission": False,
        "limits": [
            "Binary hash matches build/run manifests but the historical executable is not retained: no binary rebuild or execution was attempted.",
            "Raw final vectors are absent; reconstructing their digest plus retained successful per-slot assertions is not an independent observation of every historical returned value.",
            "A 64-bit read digest is a checksum, not a collision-free proof of every read.",
            "store.drain() is timed; Drop/store destruction and Shape destruction are not separately timed. Full lifecycle time remains null.",
            "Group uses Shape during construction even though it retains no runtime Shape. Required-support subtotal charges its entire measured Shape construction.",
            "All-executed subtotal charges Shape for every row, including common harness work, but still excludes separately unmeasured destruction, warmup and oracle work.",
            "Child wall/CPU includes all phases and process teardown but also trace/oracle/warmup/checks/formatting/I/O; it cannot isolate data-structure lifecycle or hot-loop CPU.",
            "Capacity bytes are retained source-reported Vec/object capacities, not independently measured allocation bytes, peak RSS or allocator metadata. main keeps Shape alive for every variant, even rows reporting zero required runtime shape capacity; that zero does not mean zero actual Shape allocation.",
            "Support-index counts include group owner lookups plus group traversal. Payload/hint query-word counts exclude lazy log fields and coefficient arithmetic, which have separately retained entry/evaluation counts. This logical ledger is not a count of compiled instructions or every metadata/header load.",
            "Query and update counts are scalar source-model events, not PMU/cache/DRAM traffic; native-value, TTL, transaction, concurrency and durability equivalence is absent.",
            "Three repetitions and sampled P99.9/max are descriptive; no outliers dropped, no pooled percentile or formal statistical claim."
        ],
        "shape_models": [{"k": k, "d": d, **{a: b for a, b in s.items() if a != "group_sizes"}}
                         for (k, d), s in shapes.items()],
        "trace_models": traces, "derived_run_accounting": derived,
        "summary_rule": "Three separate repetitions; each displayed quantile is the median of the three run quantiles, never a pooled quantile. Primary rate includes final drain.",
        "summaries": summaries,
    }
    payload = json.dumps(output, indent=2) + "\n"
    if args.stdout:
        print(payload, end="")
    else:
        with args.output.open("x") as stream:
            stream.write(payload)
        print(json.dumps({"status": output["status"], "rows": len(rows), "samples": sample_count,
                          "output": str(args.output), "sha256": sha(payload.encode())}))


if __name__ == "__main__":
    main()
