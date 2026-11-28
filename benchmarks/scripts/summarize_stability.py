#!/usr/bin/env python3
"""Validate and summarize the completed retained-state and checkpoint observations.

Standard library only. Run after full_study.sh finishes; incomplete inputs fail.
The windows are a chronological time series, not independent repetitions.
"""

import argparse
import csv
import json
import math
import os
from pathlib import Path
import statistics


ENGINES = ("nazo", "kevy", "valkey")
WINDOW_FIELDS = (
    "engine", "window", "observed_end_seconds", "measured_seconds", "operations",
    "tps", "p95_us", "p99_us", "p999_us", "latency_samples", "cpu_cores",
    "sampled_peak_rss_kib", "sampled_peak_pss_kib",
)
CHECKPOINT_FIELDS = (
    "index", "started_elapsed_seconds", "completed_elapsed_seconds", "checkpoint_ms",
    "committed_ops_before", "committed_ops", "wal_bytes_before", "wal_bytes_after",
    "wal_bytes_change",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def nonnegative(value, name, integer=False):
    valid = (type(value) is int if integer else type(value) in (int, float))
    require(valid and math.isfinite(value) and value >= 0, f"invalid {name}: {value!r}")
    return value


def read_rows(path):
    rows = []
    for index, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if line.strip():
            try:
                rows.append(json.loads(line))
            except ValueError as error:
                raise ValueError(f"{path}:{index}: {error}") from error
    return rows


def soak(path, engine, settings):
    rows = read_rows(path)
    require(len(rows) == settings["windows"],
            f"{path}: expected {settings['windows']} completed windows")
    first_config = rows[0]["config"]
    normalized = {k: v for k, v in first_config.items() if k != "warmup"}
    previous_end = 0.0
    windows = []
    for index, row in enumerate(rows):
        label = f"{path}: window {index}"
        require(row.get("kind") == "retained_engine_window", f"{label}: wrong record kind")
        require(row.get("harness_version", 0) >= 3, f"{label}: requires corrected worker streams and consumed expiry notifications")
        require(row["window"] == index, f"{label}: unordered or repeated window")
        c, m = row["config"], row["measurement"]
        require(c["engine"] == engine, f"{label}: wrong engine")
        require({k: v for k, v in c.items() if k != "warmup"} == normalized,
                f"{label}: configuration changed between windows")
        for field in ("workload", "threads", "shards", "keys", "payload", "ttl_ms", "maintenance_ms", "sample_every"):
            require(c[field] == settings[field], f"{label}: {field} differs from study environment")
        require(c["seconds"] == settings["seconds_per_window"] and c["repetitions"] == settings["windows"],
                f"{label}: wrong window duration/count configuration")
        require(c["mode"] == "memory" and c["pipeline"] == 1 and c["target_rate"] is None,
                f"{label}: expected memory churn without pipeline or pacing")
        nonnegative(c["warmup"], "warmup")
        require(index == 0 or c["warmup"] == 0, f"{label}: warmup repeated after the first window")
        require(m["errors"] == 0 and m["invariant_ok"] is True and m.get("first_error") is None,
                f"{label}: operation or invariant failure")
        count = nonnegative(m["successful_operations"], "successful operations", integer=True)
        require(count > 0 and count == m["attempted_operations"], f"{label}: invalid completion counts")
        elapsed = nonnegative(m["elapsed_seconds"], "measured elapsed seconds")
        observed = nonnegative(row["observed_seconds"], "observed seconds")
        require(elapsed > 0 and observed > previous_end and elapsed <= observed - previous_end + 1e-6,
                f"{label}: inconsistent observation/measurement timing")
        previous_end = observed
        tps = nonnegative(m["successful_operations_per_second"], "throughput")
        require(math.isclose(tps, count / elapsed, rel_tol=1e-9), f"{label}: throughput/count mismatch")
        require(m["latency_kind"] == "closed_loop_service_time", f"{label}: unsupported latency unit")
        q = m["latency"]
        samples = nonnegative(q["samples"], "latency samples", integer=True)
        require(samples <= count, f"{label}: more latency samples than completed pairs")
        quantiles = [nonnegative(q[key], key) for key in ("p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_sampled_ns")]
        require(quantiles == sorted(quantiles), f"{label}: unordered latency quantiles")
        window = dict(engine=engine, window=index, observed_end_seconds=observed,
                      measured_seconds=elapsed, operations=count, tps=tps,
                      p95_us=q["p95_ns"] / 1000 if samples else None,
                      p99_us=q["p99_ns"] / 1000 if samples else None,
                      p999_us=q["p999_ns"] / 1000 if samples else None,
                      latency_samples=samples)
        for source, target in (("total_mean_cpu_cores", "cpu_cores"),
                               ("sampled_total_peak_rss_kib", "sampled_peak_rss_kib"),
                               ("sampled_total_peak_pss_kib", "sampled_peak_pss_kib")):
            value = m.get(source)
            window[target] = None if value is None else nonnegative(value, source)
        windows.append(window)
    return windows, first_config


def checkpoints(path, settings):
    rows = read_rows(path)
    require(len(rows) >= 3 and rows[0].get("event") == "start" and rows[-1].get("event") == "verified",
            f"{path}: require start, at least one checkpoint, and final verified event")
    start, events, final = rows[0], rows[1:-1], rows[-1]
    for field, setting in (("requested_seconds", "seconds"), ("threads", "threads"),
                           ("keys", "keys"), ("checkpoint_interval_ms", "checkpoint_ms")):
        require(start[field] == settings[setting], f"{path}: start {field} differs from study environment")
    require(final["checkpoints"] == len(events), f"{path}: final checkpoint count disagrees with events")
    require(final["keys"] == start["keys"] and final["directory"] == start["directory"],
            f"{path}: final configuration changed")
    accepted = nonnegative(final["committed_ops"], "acknowledged commits", integer=True)
    live_sum = nonnegative(final["live_sum"], "live sum", integer=True)
    recovered_sum = nonnegative(final["recovered_sum"], "recovered sum", integer=True)
    require(accepted > 0 and accepted == live_sum == recovered_sum and final["per_key_recovery_equal"] is True,
            f"{path}: acknowledged commits, live state, or reopened state disagree")
    elapsed = nonnegative(final["elapsed_seconds"], "checkpoint experiment elapsed seconds")
    require(elapsed > 0 and math.isclose(final["ops_per_second"], accepted / elapsed, rel_tol=1e-9),
            f"{path}: final commit throughput disagrees with count/time")
    for field in ("reopen_seconds", "verification_seconds"):
        nonnegative(final[field], field)
    nonnegative(final["wal_bytes_at_stop"], "final WAL bytes", integer=True)
    nonnegative(start["setup_seconds"], "setup seconds")
    nonnegative(start["initial_wal_bytes"], "initial WAL bytes", integer=True)
    previous_end = 0.0
    previous_committed = 0
    output = []
    for index, event in enumerate(events, 1):
        require(event.get("event") == "checkpoint" and event["index"] == index,
                f"{path}: unexpected or unordered checkpoint event {index}")
        row = {key: event[key] for key in CHECKPOINT_FIELDS if key != "wal_bytes_change"}
        for key, value in row.items():
            nonnegative(value, key, integer=key not in ("started_elapsed_seconds", "completed_elapsed_seconds", "checkpoint_ms"))
        begin, end = row["started_elapsed_seconds"], row["completed_elapsed_seconds"]
        require(previous_end <= begin <= end <= elapsed + 1e-6, f"{path}: inconsistent checkpoint times")
        require(math.isclose(row["checkpoint_ms"], (end - begin) * 1000, rel_tol=1e-6, abs_tol=1e-6),
                f"{path}: checkpoint duration disagrees with timestamps")
        require(previous_committed <= row["committed_ops_before"] <= row["committed_ops"] <= accepted,
                f"{path}: inconsistent acknowledgement progress")
        previous_end, previous_committed = end, row["committed_ops"]
        row["wal_bytes_change"] = row["wal_bytes_after"] - row["wal_bytes_before"]
        output.append(row)
    return start, output, final


def fmt(value, digits=3, scale=1):
    return "—" if value is None else f"{value / scale:,.{digits}f}"


def table(lines, header, rows):
    lines.append("| " + " | ".join(header) + " |")
    lines.append("| " + " | ".join("---" for _ in header) + " |")
    for row in rows:
        lines.append("| " + " | ".join(str(value).replace("|", "\\|") for value in row) + " |")
    lines.append("")


def csv_file(path, fields, rows):
    with path.open("w", newline="", encoding="utf-8") as file:
        writer = csv.DictWriter(file, fieldnames=fields)
        writer.writeheader()
        writer.writerows(rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--results-dir", type=Path, default=Path("benchmarks/results"))
    parser.add_argument("--output-dir", type=Path, help="defaults to --results-dir")
    args = parser.parse_args()
    source, output = args.results_dir, args.output_dir or args.results_dir
    try:
        environment = json.loads((source / "full-study-environment.json").read_text())
        freeze = json.loads((source / "full-study-freeze.json").read_text())
        require(environment["git_head_at_start"] == freeze["git_head"], "environment and freeze HEAD differ")
        require(bool(freeze.get("artifacts_sha256")), "freeze manifest is not sealed")
        settings = environment["soak"]
        require(settings["engines"] == list(ENGINES) and settings["same_engine_retained"] is True
                and settings["workers_restart_between_windows"] is True and settings["workload"] == "churn"
                and settings["windows"] == 10,
                "unsupported retained-state study contract")
        series, configs = {}, []
        for engine in ENGINES:
            series[engine], config = soak(source / f"soak-{engine}.jsonl", engine, settings)
            configs.append({k: v for k, v in config.items() if k != "engine"})
        require(all(config == configs[0] for config in configs), "soak configurations differ across engines")
        start, maintenance, final = checkpoints(source / "checkpoint-soak.jsonl", environment["checkpoint_soak"])

        def link(name):
            return Path(os.path.relpath(source / name, output)).as_posix()

        lines = [
            "# Retained-state and checkpoint observations", "",
            "Generated by `benchmarks/scripts/summarize_stability.py` after validating all inputs.", "",
            f"Measurement HEAD: `{freeze['git_head']}`. Provenance: [environment](" + link("full-study-environment.json") + ") and [frozen inputs/executables](" + link("full-study-freeze.json") + ").", "",
            "## Retained-engine time series", "",
            f"Each engine retains one instance and the configured universe of {settings['keys']:,} keys across ten windows. Worker and maintenance threads restart, and histograms are reset, between windows; warm-up occurs only before the first measured window. This is a chronological observation, **not ten independent repetitions**.", "",
            "One completed operation is a GETDEL + TTL SET churn pair, not an atomic transaction or an individual protocol command. All windows passed their recorded invariant, reported zero errors, and have equal attempted/successful counts and consistent count/time throughput. Configurations are identical across engines except engine identity.", "",
            "Observed span ends at the last `observed_seconds` value and includes warm-up, bookkeeping and inter-window gaps. The sum of measured window durations excludes those periods. Total completed operations below include measured windows only, not warm-up operations.", "",
            "CPU covers the process and, for Valkey, its server. RSS/PSS are sampled simultaneous total peaks within each window, not resident-key counts or isolated engine allocation sizes. Missing readings stay missing. First-to-last movement and min/max describe these windows; neither memory drift nor a flat sequence alone proves or disproves a leak. Sampled Pxx values are not pooled across windows.", "",
        ]
        table(lines, ["Engine", "Completed churn pairs", "Observed span s", "Measured windows s", "Raw windows"], [
            [engine, f"{sum(w['operations'] for w in series[engine]):,}",
             fmt(series[engine][-1]["observed_end_seconds"]), fmt(sum(w["measured_seconds"] for w in series[engine])),
             f"[source]({link('soak-' + engine + '.jsonl')})"] for engine in ENGINES
        ])
        metrics = (("tps", "M churn pairs/s", 1e6), ("p95_us", "P95 µs", 1),
                   ("p99_us", "P99 µs", 1), ("p999_us", "P99.9 µs", 1),
                   ("latency_samples", "Latency samples", 1), ("cpu_cores", "Mean CPU cores", 1),
                   ("sampled_peak_rss_kib", "Sampled peak RSS MiB", 1024),
                   ("sampled_peak_pss_kib", "Sampled peak PSS MiB", 1024))
        for engine in ENGINES:
            windows = series[engine]
            lines += [f"### {engine}", ""]
            table(lines, ["Window", "Observed end s", "Measured s", "M pairs/s", "P95 µs", "P99 µs", "P99.9 µs", "Samples", "CPU cores", "RSS MiB", "PSS MiB"], [
                [w["window"], fmt(w["observed_end_seconds"]), fmt(w["measured_seconds"]), fmt(w["tps"], scale=1e6),
                 fmt(w["p95_us"]), fmt(w["p99_us"]), fmt(w["p999_us"]), f"{w['latency_samples']:,}",
                 fmt(w["cpu_cores"]), fmt(w["sampled_peak_rss_kib"], scale=1024), fmt(w["sampled_peak_pss_kib"], scale=1024)]
                for w in windows
            ])
            ranges = []
            for key, label, scale in metrics:
                values = [w[key] for w in windows if w[key] is not None]
                first, last = windows[0][key], windows[-1][key]
                change = "—" if first in (None, 0) or last is None else f"{(last / first - 1) * 100:+.2f}%"
                digits = 0 if key == "latency_samples" else 3
                ranges.append([label, fmt(first, digits, scale), fmt(last, digits, scale), change,
                               fmt(min(values, default=None), digits, scale), fmt(max(values, default=None), digits, scale), len(values)])
            table(lines, ["Metric", "First window", "Last window", "First → last", "Minimum", "Maximum", "Available windows"], ranges)

        durations = [row["checkpoint_ms"] for row in maintenance]
        lines += [
            "## Concurrent durable checkpoints and clean reopen", "",
            f"[Raw events]({link('checkpoint-soak.jsonl')}) retain one DurableStore while {start['threads']} writers increment the configured {start['keys']:,} native u64 counters. Requested duration: {start['requested_seconds']} s; checkpoint interval: {start['checkpoint_interval_ms']} ms. The measured interval includes worker startup and draining in-flight writes, and excludes setup/verification.", "",
            f"Observed {len(maintenance)} periodic checkpoints, matching the final verified count; the setup checkpoint is outside this count. After stopping and joining writers, live sum = recovered sum = acknowledged commits = **{final['committed_ops']:,}**, and the producer reports exact per-key recovery equality. Reopen is a clean drop/open operation, not a power-failure test.", "",
        ]
        table(lines, ["Measured s", "Acknowledged commits/s", "Checkpoint ms min / median / max", "Reopen s", "Verification s", "Initial WAL bytes", "WAL bytes after stop"], [[
            fmt(final["elapsed_seconds"]), fmt(final["ops_per_second"]),
            " / ".join(fmt(v) for v in (min(durations), statistics.median(durations), max(durations))),
            fmt(final["reopen_seconds"], 6), fmt(final["verification_seconds"], 6),
            f"{start['initial_wal_bytes']:,}", f"{final['wal_bytes_at_stop']:,}",
        ]])
        table(lines, ["Checkpoint", "Started s", "Finished s", "Duration ms", "Acknowledged before / after", "WAL before B", "WAL after B", "WAL change B"], [
            [r["index"], fmt(r["started_elapsed_seconds"]), fmt(r["completed_elapsed_seconds"]), fmt(r["checkpoint_ms"]),
             f"{r['committed_ops_before']:,} / {r['committed_ops']:,}", f"{r['wal_bytes_before']:,}", f"{r['wal_bytes_after']:,}", f"{r['wal_bytes_change']:+,}"]
            for r in maintenance
        ])
        lines += [
            "WAL sizes are observations adjacent to checkpoint while writers remain active; appends can occur between the API return and metadata sampling. Their differences are not an atomic snapshot-size or memory-reclamation measurement. The checkpoint experiment collected no RSS/PSS samples, so no checkpoint-memory claim is made.", "",
            "## Limits", "",
            "These finite observations cover one host and the recorded workload/configuration. Windowed workers are periodically restarted, and the trace contains no resident-key-count series. They do not prove long-term stability, absence of leaks, crash recovery, or power-loss durability. Separate correctness/crash tests and durable-acknowledgement experiments address other parts of that contract.", "",
            "CSV exports preserve the individual observations in `stability-windows.csv` and `stability-checkpoints.csv`; neither is combined with the independent three-round performance summary.", "",
        ]
        output.mkdir(parents=True, exist_ok=True)
        csv_file(output / "stability-windows.csv", WINDOW_FIELDS, [w for engine in ENGINES for w in series[engine]])
        csv_file(output / "stability-checkpoints.csv", CHECKPOINT_FIELDS, maintenance)
        (output / "stability-summary.md").write_text("\n".join(lines), encoding="utf-8")
        print(f"Validated 30 retained-state windows and {len(maintenance)} checkpoints; wrote summaries to {output}")
    except (OSError, ValueError, KeyError, TypeError, OverflowError) as error:
        raise SystemExit(f"Stability summary FAILED: {error}; no successful summary was generated from these inputs") from error


if __name__ == "__main__":
    main()
