#!/usr/bin/env python3
"""Derive external-screen summaries from complete, source-bound matrix receipts.

Repetitions remain separate observations. A median of run P99s is labelled as
such; no latency samples or modes are pooled across invocations.
"""
import argparse
from collections import defaultdict
import csv
import hashlib
import json
from pathlib import Path
import statistics


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def stats(values):
    observed = [value for value in values if value is not None]
    if not observed:
        return {"observations": 0, "median": None, "min": None, "max": None}
    return {"observations": len(observed), "median": statistics.median(observed),
            "min": min(observed), "max": max(observed)}


def endpoint_max(measurement, field):
    values = []
    for moment in ["before", "after"]:
        client = measurement["client_" + moment][field]
        server = measurement["server_" + moment]
        if server is None:
            values.append(client)
        else:
            server = server[field]
            values.append(None if client is None or server is None else client + server)
    # Missing either endpoint remains missing rather than substituting wrapper
    # discovery or another run's resident memory.
    return max(values) if all(value is not None for value in values) else None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("matrices", type=Path, nargs="+")
    parser.add_argument("--output-prefix", type=Path, required=True)
    args = parser.parse_args()
    grouped = defaultdict(list)
    checksums = defaultdict(set)
    sources = []
    total_rows = 0
    for directory in args.matrices:
        manifest_path = directory / "manifest.json"
        rows_path = directory / "runs.jsonl"
        completion_path = directory / "completion.json"
        manifest = json.loads(manifest_path.read_text())
        completion = json.loads(completion_path.read_text())
        assert completion["all_bindings_unchanged"], directory
        rows = [json.loads(line) for line in rows_path.read_text().splitlines()]
        assert len(rows) == completion["completed_runs"] == len(manifest["run_order"])
        sources.append({"directory": str(directory), "git_head": manifest["git_head"],
                        "binary_sha256": manifest["binary_sha256"],
                        "manifest_sha256": digest(manifest_path),
                        "runs_sha256": digest(rows_path),
                        "completion_sha256": digest(completion_path), "rows": len(rows)})
        total_rows += len(rows)
        for row in rows:
            expected_case = manifest["run_order"][row["order"]]
            assert all(row[field] == value for field, value in expected_case.items())
            assert row["binary_binding_ok"] and row["resources"]["exit_code"] == 0
            assert not row["resources"]["timed_out"]
            report = row["report"]
            measurement = report["measurement"]
            reference = row["engine"] in {"baseline", "kevy", "valkey", "generator"}
            expected_variant = "baseline" if reference else row["engine"]
            expected_engine = row["engine"] if row["engine"] in {"kevy", "valkey", "generator"} else "nazo"
            assert report["candidate_variant"] == expected_variant
            assert report["config"]["engine"] == expected_engine
            assert report["config"]["threads"] == row["threads"]
            assert report["config"]["workload"] == row["workload"]
            if "ops_per_worker" in row:
                assert report["ops_per_worker"] == row["ops_per_worker"]
            assert measurement["errors"] == 0
            workers = measurement["workers"]
            assert len(workers) == row["threads"]
            assert all(worker["errors"] == 0 and worker["attempted"] == report["ops_per_worker"]
                       for worker in workers)
            assert measurement["attempted_operations"] == row["threads"] * report["ops_per_worker"]
            assert measurement["successful_operations"] == measurement["attempted_operations"]
            mode = report["measurement_mode"]
            key = (manifest["binary_sha256"], mode, row["engine"], row["threads"], row["workload"])
            grouped[key].append(row)
            # Distinct operation prefixes are compared only when count, seed,
            # worker count, workload and mode agree within one actual binary.
            if row["engine"] != "generator":
                checksums[(manifest["binary_sha256"], mode, report["config"]["seed"],
                           row["threads"], row["workload"], report["ops_per_worker"])].add(measurement["checksum"])
            if measurement["latency"] is not None:
                assert measurement["latency"]["samples"] == measurement["attempted_operations"]
                assert all(worker["latency"]["samples"] == worker["attempted"] for worker in workers)
    assert all(len(values) == 1 for values in checksums.values()), "equal-prefix checksums disagree"
    summaries = []
    flat = []
    for (binary, mode, engine, threads, workload), rows in sorted(grouped.items()):
        measurements = [row["report"]["measurement"] for row in rows]
        base = {"binary_sha256": binary, "mode": mode, "engine": engine,
                "threads": threads, "workload": workload, "repetitions": len(rows)}
        def per_op(measurement, field, scale=1.0):
            value = measurement[field]
            return None if value is None else value * scale / measurement["attempted_operations"]
        metrics = {
            "phase_ns_per_operation": stats([per_op(m, "elapsed_seconds", 1e9) for m in measurements]),
            "operations_per_second": stats([m["operations_per_second"] for m in measurements]),
            "phase_seconds": stats([m["elapsed_seconds"] for m in measurements]),
            "total_cpu_ns_per_operation": stats([per_op(m, "total_cpu_seconds", 1e9) for m in measurements]),
            "total_mean_cpu_cores": stats([m["total_mean_cpu_cores"] for m in measurements]),
            "endpoint_rss_kib": stats([endpoint_max(m, "rss_kib") for m in measurements]),
            "endpoint_pss_kib": stats([endpoint_max(m, "pss_kib") for m in measurements]),
            "last_worker_finish_ns": stats([max(w["finish_ns"] for w in m["workers"]) for m in measurements]),
            "first_worker_finish_ns": stats([min(w["finish_ns"] for w in m["workers"]) for m in measurements]),
        }
        for quantile in ["p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns"]:
            metrics["run_latency_" + quantile] = stats([
                None if m["latency"] is None else m["latency"][quantile] for m in measurements])
        summaries.append({**base, "operations_per_worker": sorted({r["report"]["ops_per_worker"] for r in rows}),
                          "logical_masks": sorted({tuple(r.get("logical_cpu_mask", [])) for r in rows}),
                          "cpu_tick_resolution_seconds": sorted({m["resource_cpu_resolution_seconds"] for m in measurements}),
                          "metrics": metrics})
        out = dict(base)
        for metric, values in metrics.items():
            for statistic in ["median", "min", "max"]:
                out[f"{metric}_{statistic}"] = values[statistic]
        flat.append(out)
    prefix = args.output_prefix
    prefix.parent.mkdir(parents=True, exist_ok=True)
    output = {"schema": 1, "classification": "exploratory; physical admission blocked",
              "derived_by_sha256": digest(Path(__file__)), "input_receipts": sources,
              "rows": total_rows, "equal_prefix_checksum_groups": len(checksums),
              "limits": ["No hardware PMU or physical-reservation inference.",
                         "Latency fields summarize individual run quantiles; repetitions are never pooled.",
                         "Throughput and all-operation-timer modes are never pooled.",
                         "CPU remains quantized by the recorded process tick resolution; mean cores is not physical-core occupancy.",
                         "Memory is the per-run maximum of two explicitly known client/server endpoints, not a peak or allocation census.",
                         "Wrapper process-tree memory is excluded because descendant discovery is incomplete.",
                         "Equal-prefix checksum agreement is weaker than complete semantic correctness."],
              "summary": summaries}
    prefix.with_suffix(".json").write_text(json.dumps(output, indent=2) + "\n")
    with prefix.with_suffix(".csv").open("w", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(flat[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(flat)
    print(json.dumps({"rows": total_rows, "configurations": len(summaries),
                      "equal_prefix_checksum_groups": len(checksums), "output_prefix": str(prefix)}))


if __name__ == "__main__":
    main()
