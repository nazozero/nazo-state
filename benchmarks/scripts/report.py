#!/usr/bin/env python3
"""Summarize study JSONL without combining different operation or latency units.

From the repository root:
    python3 benchmarks/scripts/report.py
    python3 benchmarks/scripts/report.py --plots
    python3 benchmarks/scripts/report.py path/to/core.jsonl --output-dir /tmp/report

Python's standard library suffices for CSV/Markdown. --plots additionally needs
matplotlib. Empty/missing default study files are allowed while a study is being
prepared; explicit missing files and invalid measurements fail the report.
"""

import argparse
from collections import defaultdict
import csv
import hashlib
import json
import math
from pathlib import Path
import statistics


PHASES = ("core", "inline", "read-best", "txn-tuning", "oversubscribed", "hot", "durable", "large", "pipeline", "paced")
CONFIG_FIELDS = (
    "engine", "workload", "mode", "threads", "shards", "keys", "payload",
    "seconds", "warmup", "hot", "hot_keys", "sample_every", "ttl_ms",
    "maintenance_ms", "target_rate", "pipeline", "io_threads", "directory",
    "valkey_server",
)
PROVENANCE_FIELDS = (
    "schema", "harness_version", "rustc", "source_revision", "source_dirty", "kevy_version",
    "study_source_digest", "study_binary_sha256",
    "valkey_version", "kernel", "logical_cpus_visible",
    "histogram_significant_digits", "resource_sampling_ms",
    "storage_comparison", "workload_definition",
)
UNITS = {
    "read": "one byte-payload hit read",
    "ttl_read": "one live-TTL byte-payload hit read",
    "mixed50": "one byte-payload read or overwrite (50% probability each)",
    "write": "one owned byte-payload overwrite",
    "churn": "GETDEL + TTL SET pair; not a transaction",
    "nx": "NX decision; winner also GETDEL-releases; rejects count as decisions",
    "incr": "one atomic signed-integer increment",
    "txn": "one isolated two-key +1/-1 transaction; valid-integer success path",
}
ENGINE_ORDER = {"nazo": 0, "nazo-inline": 1, "kevy": 2, "valkey": 3, "generator": 4}


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False)


def finite_number(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def check_row(row):
    """Validate completion counts independently of the producer's invariant flag."""
    if row.get("kind") == "retained_engine_window":
        raise ValueError("retained soak windows are a time series, not independent study repetitions")
    if row.get("schema") != 1:
        raise ValueError("unsupported or missing benchmark schema")
    c, m = row["config"], row["measurement"]
    missing = set(CONFIG_FIELDS) - c.keys()
    if missing:
        raise ValueError(f"missing config fields: {sorted(missing)}")
    if c["engine"] not in ENGINE_ORDER or c["workload"] not in UNITS:
        raise ValueError("unknown engine or workload")
    if c["mode"] not in ("memory", "durable"):
        raise ValueError("unknown persistence mode")
    if c["engine"] == "nazo-inline" and (c["mode"] != "memory" or c["payload"] != 64 or c["workload"] not in ("read", "mixed50", "write")):
        raise ValueError("invalid fixed-size native-value profile")
    if c["mode"] == "durable" and c["workload"] == "txn":
        raise ValueError("durable cross-shard transaction equivalence is not established")
    if m["errors"] != 0 or m["invariant_ok"] is not True or m.get("first_error") is not None:
        raise ValueError(f"failed measurement: errors={m['errors']}, invariant={m['invariant_ok']}, first_error={m.get('first_error')}")
    count = m["successful_operations"]
    if not isinstance(count, int) or count <= 0 or count != m["attempted_operations"]:
        raise ValueError("successful/attempted operation count is inconsistent or empty")
    elapsed, tps = m["elapsed_seconds"], m["successful_operations_per_second"]
    if not finite_number(elapsed) or elapsed <= 0 or not finite_number(tps):
        raise ValueError("invalid throughput denominator")
    if not math.isclose(tps, count / elapsed, rel_tol=1e-9, abs_tol=1e-6):
        raise ValueError("reported throughput disagrees with completed operations / elapsed")
    if c["workload"] == "nx" and m["claimed"] + m["rejected"] != count:
        raise ValueError("NX claims + rejections do not cover successful decisions")
    if c["workload"] == "incr" and m["integer_sum_after"] - m["integer_sum_before"] != count:
        raise ValueError("increment sum does not equal completed increments")
    if c["workload"] == "txn" and m["integer_sum_after"] != m["integer_sum_before"]:
        raise ValueError("two-key transaction did not conserve the integer sum")
    if c["pipeline"] > 1:
        if c["engine"] != "valkey" or c["workload"] not in ("read", "write") or c["target_rate"] is not None:
            raise ValueError("unsupported pipeline scenario")
        expected_kind = "closed_loop_batch_completion"
    elif c["target_rate"] is not None:
        expected_kind = "paced_service_time_with_bounded_workers"
    else:
        expected_kind = "closed_loop_service_time"
    if m["latency_kind"] != expected_kind:
        raise ValueError("latency kind disagrees with pipeline/arrival configuration")
    for name in ("latency", "scheduled_arrival_latency", "scheduling_lateness"):
        q = m.get(name)
        if name != "latency" and c["target_rate"] is None:
            if q is not None:
                raise ValueError("scheduled latency unexpectedly present in a closed-loop run")
            continue
        if not isinstance(q, dict) or not isinstance(q["samples"], int) or q["samples"] < 0:
            raise ValueError(f"missing or invalid {name} samples")
        if q["samples"] > count // c["pipeline"]:
            raise ValueError(f"{name} has more samples than completed calls/batches")
        values = [q[k] for k in ("p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_sampled_ns")]
        if any(not finite_number(v) or v < 0 for v in values) or values != sorted(values):
            raise ValueError(f"invalid {name} quantiles")
    if c["target_rate"] is not None:
        offered, unissued = m["scheduled_arrivals"], m["unissued_arrivals"]
        if offered < count or unissued != offered - count:
            raise ValueError("paced offered/completed/unissued counts are inconsistent")
        if m["scheduled_arrival_latency"]["samples"] != m["latency"]["samples"]:
            raise ValueError("paced service and scheduled-arrival sample counts differ")
    expected_storage = c["engine"] != "generator"
    if row.get("storage_comparison") is not expected_storage:
        raise ValueError("generator diagnostic/storage-comparison flag mismatch")
    # Reject NaN/Infinity anywhere; json.loads otherwise accepts these extensions.
    canonical(row)


def scenario(row, file):
    # Seed and repetition count identify trials, not distinct workloads. Every
    # other config field (including future fields) participates in grouping.
    # Keep directory/server path: durable runs on different paths may use different
    # file systems, and different reference executables must not silently merge.
    config = {k: v for k, v in row["config"].items() if k not in ("seed", "repetitions")}
    provenance = {key: row.get(key) for key in PROVENANCE_FIELDS}
    if row.get("study_source_digest") and row.get("study_binary_sha256"):
        # Unrelated documentation/results can dirty the checkout without changing
        # the frozen measured source or executable. The raw row retains that flag.
        provenance.pop("source_dirty")
    return {
        "phase": row.get("study_phase", file.stem),
        "config": config,
        "latency_kind": row["measurement"]["latency_kind"],
        "provenance": provenance,
    }


def load_inputs(paths):
    groups = defaultdict(list)
    failures, sources, seen_trials = [], [], set()
    for file in paths:
        line_count = 0
        for line_number, line in enumerate(file.read_text().splitlines(), 1):
            if not line.strip():
                continue
            line_count += 1
            location = f"{file}:{line_number}"
            try:
                row = json.loads(line)
                check_row(row)
                group = scenario(row, file)
                key = canonical(group)
                if "study_round" in row:
                    trial = (key, row["study_round"], row["repetition"])
                    if trial in seen_trials:
                        raise ValueError("duplicate scenario/study_round/repetition; input may have been included twice")
                    seen_trials.add(trial)
                groups[key].append((row, location))
            except (ValueError, TypeError, KeyError, OverflowError) as error:
                failures.append(f"{location}: {error}")
        sources.append({"path": str(file), "rows": line_count})
    return groups, failures, sources


def median(values):
    present = [value for value in values if value is not None]
    return statistics.median(present) if present else None


def summarize(key, records, expected):
    s = json.loads(key)
    configs = [row["config"] for row, _ in records]
    measurements = [row["measurement"] for row, _ in records]
    out = {
        "scenario_id": hashlib.sha256(key.encode()).hexdigest()[:12],
        "phase": s["phase"], **s["config"],
        "operation_unit": UNITS[s["config"]["workload"]],
        "latency_kind": s["latency_kind"],
        "runs": len(records), "expected_runs": expected,
        "repetitions_complete": len(records) == expected,
        "errors": sum(m["errors"] for m in measurements),
        "invariant_ok": all(m["invariant_ok"] for m in measurements),
        "trials": canonical([{"study_round": r.get("study_round"), "repetition": r["repetition"], "seed": r["config"]["seed"]} for r, _ in records]),
        "sources": canonical([location for _, location in records]),
        "config_json": canonical(s["config"]),
        "provenance_json": canonical(s["provenance"]),
    }
    if s["config"]["engine"] == "generator":
        out["operation_unit"] = "generator/checksum loop; no storage operation"
    metrics = {
        "tps": [m["successful_operations_per_second"] for m in measurements],
        "elapsed_seconds": [m["elapsed_seconds"] for m in measurements],
        "successful_operations": [m["successful_operations"] for m in measurements],
        "cpu_cores": [m.get("total_mean_cpu_cores") for m in measurements],
        "cpu_ns_per_logical_operation": [
            m["total_mean_cpu_cores"] * m["elapsed_seconds"] * 1e9 / m["successful_operations"]
            if m.get("total_mean_cpu_cores") is not None else None for m in measurements
        ],
        "peak_rss_kib": [m.get("sampled_total_peak_rss_kib") for m in measurements],
        "peak_pss_kib": [m.get("sampled_total_peak_pss_kib") for m in measurements],
        "claimed_per_second": [m["claimed_per_second"] for m in measurements],
        "rejected_per_second": [m["rejected_per_second"] for m in measurements],
        "scheduled_arrivals": [m.get("scheduled_arrivals") for m in measurements],
        "unissued_arrivals": [m.get("unissued_arrivals") for m in measurements],
        "unissued_fraction": [
            m["unissued_arrivals"] / m["scheduled_arrivals"] if m.get("scheduled_arrivals") else None
            for m in measurements
        ],
    }
    for name, values in metrics.items():
        present = [value for value in values if value is not None]
        out[name + "_median"] = median(values)
        out[name + "_min"] = min(present, default=None)
        out[name + "_max"] = max(present, default=None)
        out[name + "_runs"] = len(present)
    for source, prefix in (("latency", "service"), ("scheduled_arrival_latency", "scheduled"), ("scheduling_lateness", "lateness")):
        histograms = [m[source] for m in measurements if m.get(source) is not None]
        out[prefix + "_samples_min"] = min((q["samples"] for q in histograms), default=None)
        out[prefix + "_samples_total"] = sum(q["samples"] for q in histograms)
        out[prefix + "_quantile_runs"] = sum(q["samples"] > 0 for q in histograms)
        for quantile in ("p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_sampled_ns"):
            values = [q[quantile] for q in histograms if q["samples"] > 0]
            out[f"{prefix}_{quantile}_median"] = median(values)
            out[f"{prefix}_{quantile}_min"] = min(values, default=None)
            out[f"{prefix}_{quantile}_max"] = max(values, default=None)
    # Samples across rounds are counted for audit only; their histograms are not
    # available in JSONL and are NEVER pooled to invent an aggregate percentile.
    out["p999_tail_samples_min_expected"] = out["service_samples_min"] * 0.001
    out["trial_seed_count"] = len({c["seed"] for c in configs})
    return out


def sort_key(row):
    phase_index = PHASES.index(row["phase"]) if row["phase"] in PHASES else len(PHASES)
    return (phase_index, row["phase"], row["mode"], row["workload"], row["threads"],
            row["target_rate"] or 0, row["hot"], row["hot_keys"], row["pipeline"],
            ENGINE_ORDER[row["engine"]], row["scenario_id"])


def cell(value):
    return str(value).replace("|", "\\|").replace("\n", " ")


def number(value, digits=2, scale=1):
    if value is None:
        return "—"
    return f"{value / scale:,.{digits}f}"


def engine_label(row):
    if row["engine"] == "valkey":
        return f"Valkey TCP, depth {row['pipeline']}, I/O {row['io_threads']}"
    if row["engine"] == "generator":
        return "Generator (no storage)"
    return f"{row['engine'].capitalize()}, {row['shards']} shards"


def markdown(rows, sources, absent, expected, plots):
    lines = [
        "# Reproducible benchmark summary", "",
        "This file is generated by `benchmarks/scripts/report.py`; raw JSONL and command manifests remain the source of truth.", "",
        f"Validated {sum(s['rows'] for s in sources)} measurements in {len(rows)} distinct scenarios. Target: {expected} repetitions per scenario. Failed measurements, inconsistent completion counts and duplicate study trials stop report generation.", "",
        "## Reading the measurements", "",
        "Each reported TPS, CPU value, memory peak and Pxx is the **median of per-run measurements**. P95/P99/P99.9 are medians of each run's sampled percentile, not percentiles of samples pooled across runs. Min/max columns in CSV and plot whiskers show the observed run range, not confidence intervals. Minimum sample counts are retained; a low sample count limits tail estimates. Missing resource readings remain missing, with the number of available runs in CSV.", "",
        "CPU includes the client and, for Valkey, its server. CPU ns/op is computed for each run as total CPU cores × elapsed seconds × 10⁹ / completed logical operations before taking the median. RSS/PSS are medians of sampled simultaneous total peaks, not a sum of separate process high-water marks. PSS is useful when shared pages would be double-counted by RSS. Neither field is a lifetime peak.", "",
        "Closed-loop latency is service time at saturation; it does not measure queueing before the call and must not be described as open-loop latency. Paced results separately show service time, scheduled-arrival latency, scheduling lateness and unissued arrivals. Bounded workers do not create a lossless unbounded arrival queue: unissued arrivals have no completed-request latency. Pipeline latency is completion of the entire batch; its throughput counts completed commands and its CPU ns/op is per command.", "",
        "Byte reads/overwrites, native signed-integer operations, two-key transactions, churn pairs and NX decisions have different operation units. Embedded reads borrow native values; Valkey rows include loopback TCP request/reply processing. NX rejected claims count as completed decisions; winner and rejection rates are also reported. Churn counts a GETDEL + TTL SET pair, which is not a transaction. Durable rows use synchronous acknowledgement; a cross-shard durable transaction comparison is rejected. Reference native-integer representation details are retained in each row's workload definition; equal command semantics do not imply equal in-memory encoding.", "",
        "The separate inline phase stores an owned native `[u8; 64]` in Nazo instead of a dynamic `Vec<u8>`. The logical operations on 16-byte keys and 64-byte values are the same, but the value representation avoids an independent payload allocation. This fixed-size native-value result must not replace the generic dynamic-byte result. It uses ordinary keyed hashing and lookup, not prepared reads.", "",
        "Grouping uses the complete config except trial seed/repetition count, plus source/compiler/reference versions, measured source and binary hashes, resource resolution, workload definition and latency kind. When those hashes are available, the whole-checkout dirty flag is retained in raw rows but excluded from grouping, because unrelated documentation edits cannot change the frozen measured executable. The CSV retains config/provenance, seeds and raw source line locations. CPU affinity is recorded by the study command manifests; the executable's visible CPU count alone is not an affinity description. Valkey TCP depth 1 and pipelined results are never merged.", "",
        "## Inputs", "", "| File | Measurement rows |", "| --- | ---: |",
    ]
    lines += [f"| {cell(s['path'])} | {s['rows']} |" for s in sources]
    if not sources:
        lines.append("| No input files yet | 0 |")
    if absent:
        lines += ["", "Default study files not yet present: " + ", ".join(f"`{p}`" for p in absent) + "."]
    incomplete = [r for r in rows if not r["repetitions_complete"]]
    if incomplete:
        lines += ["", f"**Partial/repeated study:** {len(incomplete)} scenarios do not contain exactly {expected} repetitions. Their actual run counts are shown; do not treat these as complete three-round results."]
    if not rows:
        lines += ["", "No results are available yet. No performance claim is inferred from this empty report."]
    superseded = [r for r in rows if (json.loads(r["provenance_json"]).get("harness_version") or 1) < 2]
    if superseded:
        lines += ["", "**Superseded workload generator:** this report includes historical rows from harness version 1 (or an unversioned build). Its SplitMix worker streams were offset by one output instead of independently initialized. Those rows are preserved for audit and must not establish engine rankings. Version 2 and later are grouped separately."]
    undrained = [r for r in rows if r["engine"] == "kevy" and r["workload"] == "churn"
                 and (json.loads(r["provenance_json"]).get("harness_version") or 1) < 3]
    if undrained:
        lines += ["", "**Reference maintenance diagnostic:** these historical Kevy churn rows predate harness version 3's consumption of unused expiry notifications. The unconsumed queue can accumulate memory in this workload. Use the maintained version 3 reference for the final state-only comparison; retain old rows to inspect the maintenance omission."]
    for phase in dict.fromkeys(r["phase"] for r in rows):
        lines += ["", f"## {cell(phase)}", ""]
        phase_rows = [r for r in rows if r["phase"] == phase]
        # Split by the actual logical unit as well, so a generator diagnostic
        # cannot inherit a storage-operation description from its workload name.
        sections = defaultdict(list)
        for row in phase_rows:
            sections[(row["mode"], row["workload"], row["latency_kind"], row["operation_unit"])].append(row)
        for (mode, workload, kind, unit), section in sections.items():
            lines += [f"### {cell(mode)} / {cell(workload)} / {cell(kind)}", "", f"One logical operation: {cell(unit)}.", "",
                      "| ID | Engine/config | Workers | Distribution | Keys × payload B | Runs | M op/s | P95 µs | P99 µs | P99.9 µs | Min samples | CPU cores | CPU ns/op | RSS MiB | PSS MiB |",
                      "| --- | --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"]
            for r in section:
                distribution = f"90% / {r['hot_keys']} hot keys" if r["hot"] else "uniform"
                label = engine_label(r) + f"; sample 1/{r['sample_every']}"
                if r["target_rate"] is not None:
                    label += f"; offered {r['target_rate']:,}/s"
                shape = f"{r['keys']:,} × native/reference integer" if workload in ("incr", "txn") else f"{r['keys']:,} × {r['payload']}"
                fields = [r["scenario_id"], label, r["threads"], distribution,
                          shape, r["runs"], number(r["tps_median"], 3, 1e6),
                          number(r["service_p95_ns_median"], 3, 1000), number(r["service_p99_ns_median"], 3, 1000),
                          number(r["service_p999_ns_median"], 3, 1000), r["service_samples_min"], number(r["cpu_cores_median"]),
                          number(r["cpu_ns_per_logical_operation_median"]), number(r["peak_rss_kib_median"], 2, 1024), number(r["peak_pss_kib_median"], 2, 1024)]
                lines.append("| " + " | ".join(cell(f) for f in fields) + " |")
            if workload == "nx":
                lines += ["", "| ID | Claims/s median | Rejected decisions/s median |", "| --- | ---: | ---: |"]
                lines += [f"| {r['scenario_id']} | {number(r['claimed_per_second_median'])} | {number(r['rejected_per_second_median'])} |" for r in section]
            if kind == "paced_service_time_with_bounded_workers":
                lines += ["", "| ID | Scheduled P95 µs | Scheduled P99 µs | Scheduled P99.9 µs | Lateness P99 µs | Min scheduled samples | Unissued median | Unissued maximum | Unissued % median |",
                          "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"]
                for r in section:
                    fields = [r["scenario_id"], number(r["scheduled_p95_ns_median"], 3, 1000), number(r["scheduled_p99_ns_median"], 3, 1000),
                              number(r["scheduled_p999_ns_median"], 3, 1000), number(r["lateness_p99_ns_median"], 3, 1000),
                              r["scheduled_samples_min"], number(r["unissued_arrivals_median"], 0), number(r["unissued_arrivals_max"], 0),
                              number(r["unissued_fraction_median"], 3, 0.01)]
                    lines.append("| " + " | ".join(cell(f) for f in fields) + " |")
    if plots:
        lines += ["", "## Figures", "", "Bars/points show medians across runs; whiskers show the observed run range. Figures use only the labelled operation/latency interpretation. Pipeline figures stand separately.", ""]
        lines += [f"![{cell(p.stem)}]({p.name})" for p in plots]
    lines += ["", "Exact timing, TTL/maintenance parameters, engine settings, sample availability and provenance for every scenario are in `summary.csv`. The table ID links an abbreviated row to that full record.", ""]
    return "\n".join(lines)


def write_csv(path, rows):
    base = ["scenario_id", "phase", *CONFIG_FIELDS, "operation_unit", "latency_kind", "runs", "expected_runs", "repetitions_complete"]
    fields = base + sorted(set().union(*(r.keys() for r in rows)) - set(base)) if rows else base
    with path.open("w", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=fields)
        writer.writeheader()
        writer.writerows(rows)


def plot_context(row):
    config = json.loads(row["config_json"])
    for key in ("engine", "threads", "shards", "io_threads", "sample_every", "pipeline"):
        config.pop(key, None)
    # Core defaults can differ by engine only in execution settings shown in
    # labels. Other config changes create a separate figure, never an average.
    provenance = json.loads(row["provenance_json"])
    return canonical({"phase": row["phase"], "config": config,
                      "harness_version": provenance["harness_version"],
                      "source_digest": provenance["study_source_digest"],
                      "binary_sha256": provenance["study_binary_sha256"],
                      "revision": provenance["source_revision"], "rustc": provenance["rustc"],
                      "kernel": provenance["kernel"], "cpus": provenance["logical_cpus_visible"]})


def make_plots(rows, directory):
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.patches import Patch
    from matplotlib.ticker import FuncFormatter, LogLocator

    colors = {"nazo": "#166534", "nazo-inline": "#0e7490", "kevy": "#1d4ed8", "valkey": "#b45309"}
    paths = []
    groups = defaultdict(list)
    for row in rows:
        if (json.loads(row["provenance_json"]).get("harness_version") or 1) < 2:
            continue
        if (row["phase"] == "core" and row["mode"] == "memory" and row["threads"] in (1, 8)
                and row["workload"] in ("read", "mixed50", "write", "incr") and not row["hot"]
                and row["pipeline"] == 1 and row["target_rate"] is None and row["engine"] in ("nazo", "kevy", "valkey")):
            groups[("memory", plot_context(row))].append(row)
        elif row["phase"] == "pipeline" and row["engine"] == "valkey" and row["mode"] == "memory":
            # Separate worker counts, then facet by I/O threads inside each
            # figure. Every depth/config remains its own measured scenario.
            context = json.loads(plot_context(row))
            context["pipeline_workers"] = row["threads"]
            groups[("pipeline", canonical(context))].append(row)
    for (kind, context), entries in groups.items():
        facets = (sorted({(r["threads"], r["io_threads"]) for r in entries}) if kind == "pipeline"
                  else [(count, None) for count in sorted({r["threads"] for r in entries})])
        figure, axes = plt.subplots(2, len(facets), figsize=(max(6.5, 5.5 * len(facets)), 8.6),
                                   sharex="col", sharey="row", squeeze=False)
        for column, (count, io_threads) in enumerate(facets):
            selected = sorted([r for r in entries if r["threads"] == count
                               and (io_threads is None or r["io_threads"] == io_threads)],
                              key=lambda r: (r["pipeline"], ENGINE_ORDER[r["engine"]], r["shards"], r["scenario_id"]))
            labels = []
            for row in selected:
                if kind == "pipeline":
                    name = f"Depth {row['pipeline']}"
                elif row["engine"] == "valkey":
                    name = f"Valkey TCP\nDepth {row['pipeline']}; I/O {row['io_threads']}"
                else:
                    name = engine_label(row)
                labels.append(f"{name}\nsample 1/{row['sample_every']}; {row['runs']} runs")
            throughput_label = "Million completed commands/s" if kind == "pipeline" else "Million completed operations/s"
            latency_label = "Batch-completion P99 (µs, log scale)" if kind == "pipeline" else "Closed-loop service P99 (µs, log scale)"
            for row_index, metric, scale, ylabel in ((0, "tps", 1e6, throughput_label), (1, "service_p99_ns", 1000, latency_label)):
                axis = axes[row_index][column]
                valid = [(i, r) for i, r in enumerate(selected) if r[metric + "_median"] is not None]
                x = [i for i, _ in valid]
                values = [r[metric + "_median"] / scale for _, r in valid]
                lower = [(r[metric + "_median"] - r[metric + "_min"]) / scale for _, r in valid]
                upper = [(r[metric + "_max"] - r[metric + "_median"]) / scale for _, r in valid]
                if metric == "tps":
                    axis.bar(x, values, color=[colors[r["engine"]] for _, r in valid], yerr=[lower, upper], capsize=3)
                else:
                    for point, (index, row) in enumerate(valid):
                        axis.errorbar(index, values[point], yerr=[[lower[point]], [upper[point]]],
                                      fmt="o", color=colors[row["engine"]], markersize=6,
                                      capsize=4, elinewidth=1.2)
                axis.set_xticks(range(len(selected)), labels, fontsize=8)
                axis.tick_params(axis="x", labelbottom=(row_index == 1))
                if column == 0:
                    axis.set_ylabel(ylabel)
                axis.grid(axis="y", alpha=0.2)
                axis.set_axisbelow(True)
            worker_label = f"{count} worker" + ("s" if count != 1 else "")
            axes[0][column].set_title(f"I/O threads: {io_threads}; {worker_label}" if kind == "pipeline" else worker_label)
            axes[1][column].set_xlabel("Pipeline depth (commands per batch)" if kind == "pipeline" else "Engine and shard / TCP configuration")
        # Set the shared throughput baseline after all facets have contributed
        # their data limits. Latency has a positive logarithmic scale instead.
        axes[0][0].set_ylim(bottom=0)
        # Populate error-bar data limits in linear coordinates before changing
        # the shared scale; otherwise collection limits can mix log/raw values.
        axes[1][0].set_yscale("log")
        axes[1][0].yaxis.set_major_locator(LogLocator(base=10, subs=(1, 2, 5)))
        axes[1][0].yaxis.set_major_formatter(FuncFormatter(lambda value, _: f"{value:g}"))
        first = entries[0]
        title = f"{first['phase']} / {first['workload']} — {first['keys']:,} keys, {first['payload']} byte payload"
        if first["workload"] in ("incr", "txn"):
            title = f"{first['phase']} / {first['workload']} — {first['keys']:,} keys, native i64 / reference integer commands"
        if kind == "pipeline":
            title += "\nValkey TCP pipeline; throughput per command, latency per whole batch"
        else:
            title += "\nMemory, uniform keys, TCP depth 1 for Valkey"
        title += f"; {first['seconds']:g} s measured + {first['warmup']:g} s warm-up"
        figure.suptitle(title, fontsize=12)
        legend_names = {"nazo": "Nazo (embedded)", "kevy": "Kevy (embedded)", "valkey": "Valkey (loopback TCP)"}
        engines = sorted({r["engine"] for r in entries}, key=lambda engine: ENGINE_ORDER[engine])
        figure.legend(handles=[Patch(facecolor=colors[engine], label=legend_names[engine]) for engine in engines],
                      loc="lower center", bbox_to_anchor=(0.5, 0.065), ncol=len(engines), frameon=False, fontsize=9)
        quantile_kind = "whole-batch completion" if kind == "pipeline" else "closed-loop service"
        figure.text(0.5, 0.01, "Bars and points: medians across runs; whiskers: observed min–max, not confidence intervals.\n"
                    f"Each P99 point is the median of per-run sampled {quantile_kind} quantiles; no pooling across runs or open-loop inference.",
                    ha="center", fontsize=8.5)
        figure.tight_layout(rect=(0, 0.12, 1, 0.91))
        identifier = hashlib.sha256(context.encode()).hexdigest()[:8]
        path = directory / f"{kind}-{first['workload']}-{identifier}.svg"
        figure.savefig(path, format="svg", metadata={"Date": None})
        plt.close(figure)
        paths.append(path)
    return paths


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("inputs", type=Path, nargs="*")
    parser.add_argument("--results-dir", type=Path, default=Path("benchmarks/results"))
    parser.add_argument("--output-dir", type=Path, default=Path("benchmarks/results"))
    parser.add_argument("--expected-repetitions", type=int, default=3)
    parser.add_argument("--plots", action="store_true", help="also create standard matplotlib SVG figures")
    args = parser.parse_args()
    if args.expected_repetitions < 1:
        parser.error("--expected-repetitions must be positive")
    requested = args.inputs or [args.results_dir / f"{phase}.jsonl" for phase in PHASES]
    absent = [p for p in requested if not p.is_file()]
    if args.inputs and absent:
        parser.error("missing explicit inputs: " + ", ".join(map(str, absent)))
    paths = [p for p in requested if p.is_file()]
    if len({p.resolve() for p in paths}) != len(paths):
        parser.error("an input file was specified more than once")
    groups, failures, sources = load_inputs(paths)
    args.output_dir.mkdir(parents=True, exist_ok=True)
    validation = {"valid": not failures, "sources": sources, "missing_default_inputs": list(map(str, absent)), "failures": failures}
    (args.output_dir / "summary.validation.json").write_text(json.dumps(validation, indent=2) + "\n")
    if failures:
        # Do not leave a previous successful aggregate looking current.
        (args.output_dir / "summary.md").write_text("# Benchmark validation failed\n\nNo aggregate was produced. See `summary.validation.json` and retained raw JSONL.\n\n" + "\n".join(f"- {cell(f)}" for f in failures) + "\n")
        write_csv(args.output_dir / "summary.csv", [])
        raise SystemExit(f"{len(failures)} invalid measurements; see {args.output_dir / 'summary.validation.json'}")
    rows = sorted((summarize(key, records, args.expected_repetitions) for key, records in groups.items()), key=sort_key)
    plots = []
    if args.plots and rows:
        try:
            plots = make_plots(rows, args.output_dir)
        except ImportError as error:
            raise SystemExit("--plots requires matplotlib; install it or omit --plots") from error
    write_csv(args.output_dir / "summary.csv", rows)
    (args.output_dir / "summary.md").write_text(markdown(rows, sources, absent, args.expected_repetitions, plots))
    print(f"Validated {sum(s['rows'] for s in sources)} measurements; wrote {len(rows)} scenarios to {args.output_dir}")


if __name__ == "__main__":
    main()
