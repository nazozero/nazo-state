#!/usr/bin/env python3
"""Independently check saved R8 external observations; never launch a workload.

This file does not import the campaign runner or its qualification calculator.
It verifies the declared matrix, every retained histogram and arithmetic field,
then reports all runs and same-repeat ratios. It cannot reconstruct unexported
warmup histories or final values; the source-bound child performs those checks.
"""
import argparse
from collections import Counter, defaultdict
from datetime import datetime, timezone
import gzip
import hashlib
import json
import math
from pathlib import Path
import statistics


ROOT = Path(__file__).resolve().parents[3]
HERE = ROOT / "research/42-complete-engine-round8"
SUITES = ("primary", "maintenance", "tuning", "pipeline", "durable")
ENGINES = ("baseline", "f7", "nazo", "kevy", "redis", "valkey")
SERVERS = ("redis", "valkey")
CLASSES = ("read_operations", "write_operations", "churn_pairs", "transactions")
PLAN_FIELDS = ("rep", "engine", "workload", "threads", "phase", "shards",
               "pipeline", "mode", "keys", "seconds", "seed", "io_threads")
GROUP_FIELDS = ("suite", "mode", "workload", "threads", "shards", "keys",
                "pipeline", "io_threads", "phase")
QUANTILES = {"p50_ns": (1, 2), "p95_ns": (95, 100), "p99_ns": (99, 100),
             "p999_raw_ns": (999, 1000)}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def digest(path):
    return sha(Path(path).read_bytes())


def close(actual, expected):
    assert isinstance(actual, (int, float)) and math.isfinite(actual)
    assert math.isclose(actual, expected, rel_tol=2e-12, abs_tol=1e-8), (actual, expected)


def nonnegative(value):
    assert isinstance(value, (int, float)) and math.isfinite(value) and value >= 0, value


def integer(value):
    assert isinstance(value, int) and not isinstance(value, bool) and value >= 0, value


def plan_key(item):
    return tuple(item.get(k, 1) if k == "io_threads" else item[k] for k in PLAN_FIELDS)


def expected_plan(suite):
    """The independently transcribed finite matrix, including the I/O-thread axis."""
    records = []
    for rep in range(3):
        def add(engine, work, workers, phase, shards=256, pipeline=1, mode="memory", io=1):
            seconds = 8 if phase == "latency" and engine in SERVERS else 2
            if mode == "durable":
                seconds = (90 if workers == 1 else 50) if phase == "latency" else 3
            records.append(dict(rep=rep, engine=engine, workload=work, threads=workers,
                                phase=phase, shards=shards, pipeline=pipeline, mode=mode,
                                keys=1024 if mode == "durable" else 65536, seconds=seconds,
                                seed=0x42080000 + rep, io_threads=io))
        if suite == "primary":
            for engine in ENGINES:
                for work in ("read", "changing_write", "mixed50", "churn", "tx2"):
                    for workers in (1, 4):
                        for phase in ("throughput", "latency"):
                            add(engine, work, workers, phase)
        elif suite == "maintenance":
            for engine in ("nazo", "kevy", "redis", "valkey"):
                for phase in ("throughput", "latency"):
                    add(engine, "ttl_read", 4, phase)
            for work in ("read", "mixed50"):
                for workers in (1, 4):
                    add("generator", work, workers, "throughput")
        elif suite == "tuning":
            for engine in ("baseline", "f7", "nazo", "kevy"):
                for shards in (1, 16):
                    for phase in ("throughput", "latency"):
                        add(engine, "tx2", 4, phase, shards=shards)
                for phase in ("throughput", "latency"):
                    add(engine, "read", 4, phase, shards=64)
        elif suite == "pipeline":
            for engine in SERVERS:
                for work in ("read", "write"):
                    for io in (1, 4):
                        for phase in ("throughput", "latency"):
                            add(engine, work, 4, phase, pipeline=32, io=io)
        elif suite == "durable":
            for engine in ("nazo", "kevy", "redis", "valkey"):
                for workers in (1, 4):
                    for phase in ("throughput", "latency"):
                        add(engine, "changing_write", workers, phase, mode="durable")
        else:
            raise AssertionError(f"unreviewed suite {suite}")
    return records


def histogram(buckets, samples):
    integer(samples)
    assert all(isinstance(b, list) and len(b) == 2 for b in buckets)
    for upper, count in buckets:
        integer(upper)
        integer(count)
        assert count > 0
        # Histogram::new(3): unit magnitude zero, 2048 sub-buckets.
        width = 1 << max(0, upper.bit_length() - 11)
        assert upper % width == width - 1, (upper, width)
    assert all(buckets[i][0] < buckets[i + 1][0] for i in range(len(buckets) - 1))
    assert sum(count for _, count in buckets) == samples
    if not samples:
        assert not buckets
        return {**dict.fromkeys(QUANTILES, 0), "max_sampled_ns": 0}
    ranks = {field: (samples * num + den - 1) // den
             for field, (num, den) in QUANTILES.items()}
    found, cumulative = {}, 0
    for upper, count in buckets:
        cumulative += count
        for field, rank in ranks.items():
            if field not in found and cumulative >= rank:
                found[field] = upper
    assert len(found) == len(QUANTILES)
    found["max_sampled_ns"] = buckets[-1][0]
    return found


def check_quantiles(latency, samples):
    assert latency["samples"] == samples
    assert latency["p999_min_samples"] == 100000
    values = [latency[k] for k in (*QUANTILES, "max_sampled_ns")]
    assert all(isinstance(v, int) and v >= 0 for v in values)
    assert values == sorted(values)
    if samples >= 100000:
        assert latency["p999_ns"] == latency["p999_raw_ns"]
    else:
        assert latency["p999_ns"] is None
    if samples == 0:
        assert values == [0] * len(values)


def usage(u):
    for field in ("rss_kib", "pss_kib"):
        integer(u[field])
    if u["cpu_seconds"] is not None:
        nonnegative(u["cpu_seconds"])
    if u["lifetime_rss_peak_kib"] is not None:
        integer(u["lifetime_rss_peak_kib"])


def config_from_argv(argv):
    assert len(argv) % 2 == 1
    options = dict(zip(argv[1::2], argv[2::2]))
    assert len(options) * 2 + 1 == len(argv), "duplicate command option"
    return options


def inspect_row(row, task, suite):
    assert row["returncode"] == 0 and row["timed_out"] is False
    assert plan_key(row) == plan_key(task)
    report = json.loads(row["stdout"])
    assert report["harness"] == "complete-r8-v1"
    c, result = report["config"], report["result"]
    m = result["measurement"]
    argv = config_from_argv(row["argv"])
    for key in ("engine", "workload", "threads", "shards", "pipeline", "mode", "keys", "seconds", "seed"):
        assert c[key] == task[key], (key, c[key], task[key])
        assert argv["--" + key] == str(task[key])
    assert c["pass"] == task["phase"] == argv["--pass"]
    assert c["io_threads"] == task.get("io_threads", 1) == int(argv["--io-threads"])
    assert c["payload"] == int(argv["--payload"]) == 64
    assert c["warmup"] == float(argv["--warmup"]) == 0.25
    assert c["maintenance_ms"] == int(argv["--maintenance-ms"]) == 100
    assert c["ttl_ms"] == 3600000
    assert c["directory"] == argv["--directory"]
    is_server = c["engine"] in SERVERS
    assert c["server"] == argv.get("--server")
    assert is_server == (c["server"] is not None)

    operations = m["operations"]
    integer(operations)
    assert operations > 0 and m["errors"] == 0
    assert len(m["workers"]) == c["threads"]
    assert sorted(w["worker_id"] for w in m["workers"]) == list(range(c["threads"]))
    assert m["clock_check_interval_operations_per_worker"] == 64 * c["pipeline"]
    instrumented = c["pass"] == "latency"
    assert m["instrumented"] is instrumented
    assert m["latency_kind"] == ("closed_loop_batch_completion" if c["pipeline"] > 1
                                  else "closed_loop_service_time")
    for worker in m["workers"]:
        integer(worker["operations"])
        assert worker["operations"] % (64 * c["pipeline"]) == 0
        assert sum(worker[k] for k in CLASSES) == worker["operations"]
        for k in CLASSES:
            integer(worker[k])
        nonnegative(worker["worker_cpu_ns"])
        assert worker["elapsed_seconds"] >= c["seconds"]
        check_quantiles(worker["latency"], worker["operations"] // c["pipeline"] if instrumented else 0)
    for field in ("operations", "worker_cpu_ns", *CLASSES):
        assert sum(w[field] for w in m["workers"]) == m[field], field
    assert sum(m[k] for k in CLASSES) == operations
    expected_class = {"read": "read_operations", "miss": "read_operations", "ttl_read": "read_operations",
                      "write": "write_operations", "changing_write": "write_operations",
                      "churn": "churn_pairs", "tx2": "transactions"}.get(c["workload"])
    if expected_class:
        assert m[expected_class] == operations
    else:
        assert c["workload"] == "mixed50" and m["churn_pairs"] == m["transactions"] == 0
    maintenance = c["workload"] in ("ttl_read", "churn") and not is_server
    if maintenance:
        assert m["maintenance_calls"] > 0
        assert m["maintenance_completion_seconds"] >= max(w["elapsed_seconds"] for w in m["workers"])
    else:
        assert m["maintenance_calls"] == m["maintenance_completion_seconds"] == 0
    wall = max(c["seconds"], m["maintenance_completion_seconds"],
               *(w["elapsed_seconds"] for w in m["workers"]))
    close(m["elapsed_seconds"], wall)
    close(m["operations_per_second"], operations / wall)
    assert row["process_seconds"] >= wall, (row["process_seconds"], wall)
    samples = operations // c["pipeline"] if instrumented else 0
    hdr = m["latency_hdr"]
    assert hdr["significant_digits"] == 3 and hdr["encoding"] == "[inclusive_bucket_upper_ns,count]"
    q = histogram(hdr["recorded_buckets"], samples)
    check_quantiles(m["latency"], samples)
    for field, expected in q.items():
        assert m["latency"][field] == expected, (field, m["latency"][field], expected)
    assert sum(w["latency"]["samples"] for w in m["workers"]) == samples
    assert m["latency"]["max_sampled_ns"] == max(w["latency"]["max_sampled_ns"] for w in m["workers"])

    for field in ("client_before", "client_after"):
        usage(m[field])
    server_cpu = 0
    if is_server:
        for field in ("server_before", "server_after"):
            usage(m[field])
            assert m[field]["cpu_seconds"] is not None
        server_cpu = (m["server_after"]["cpu_seconds"] - m["server_before"]["cpu_seconds"]) * 1e9
        nonnegative(server_cpu)
        close(m["server_cpu_ns"], server_cpu)
    else:
        assert m["server_before"] is None and m["server_after"] is None and m["server_cpu_ns"] is None
    integer(m["client_cpu_ns"])
    assert m["client_cpu_ns"] >= m["worker_cpu_ns"]
    total_cpu = m["client_cpu_ns"] + server_cpu
    close(m["total_cpu_ns_per_operation"], total_cpu / operations)
    close(m["total_mean_cpu_cores"], total_cpu / 1e9 / wall)
    for measure in ("rss_kib", "pss_kib"):
        for side in ("client", "server") if is_server else ("client",):
            assert m[side + "_sampled_peak"][measure] >= max(m[side + "_before"][measure], m[side + "_after"][measure])
        endpoint_totals = [m["client_" + point][measure] + (m["server_" + point][measure] if is_server else 0)
                           for point in ("before", "after")]
        total_peak = m["total_sampled_peak"][measure]
        assert total_peak >= max(endpoint_totals)
        assert total_peak <= m["client_sampled_peak"][measure] + (m["server_sampled_peak"][measure] if is_server else 0)

    oracle = result["oracle"]
    if c["engine"] == "generator":
        assert oracle == {"kind": "generator_no_engine", "verified_keys": 0}
    else:
        assert oracle["passed"] is True and oracle["verified_keys"] == c["keys"]
        assert oracle["kind"] == ("exact_per_key_net_delta" if c["workload"] == "tx2" else "exact_key_and_version_full_payload")
        assert 0 <= oracle["changed_keys"] <= c["keys"]
        if c["workload"] in ("read", "ttl_read", "miss"):
            assert oracle["changed_keys"] == 0
    if c["mode"] == "durable":
        assert result["clean_reopen_oracle"] == oracle
    else:
        assert "clean_reopen_oracle" not in result

    rewrite_disabled = None
    if is_server:
        cfg = result["effective_configuration"]
        expected = {"appendonly": "yes" if c["mode"] == "durable" else "no", "appendfsync": "always",
                    "no-appendfsync-on-rewrite": "no", "maxmemory": "0", "maxmemory-policy": "noeviction",
                    "io-threads": str(c["io_threads"]), "hz": "10"}
        for key, value in expected.items():
            assert cfg[key] == value, (key, cfg[key], value)
        rewrite_disabled = cfg.get("auto-aof-rewrite-percentage") == "0"
        assert rewrite_disabled, "append-only server tier requires explicit disabled automatic AOF rewrite"
        info = dict(line.strip().split(":", 1) for line in cfg["server_info"].splitlines()
                    if ":" in line and not line.startswith("#"))
        assert int(info["process_id"]) > 0

    anomalies = []
    for side, snapshots in (
        ("client", [("process_start", report["process_start"]), ("data_only", report["data_only"]),
                    ("populated", result["populated_client"]), ("before", m["client_before"]), ("after", m["client_after"])]),
        ("server", [("populated", result["populated_server"]), ("before", m["server_before"]), ("after", m["server_after"])]),
    ):
        previous = None
        for label, snapshot in snapshots:
            if snapshot is None or snapshot["lifetime_rss_peak_kib"] is None:
                continue
            value = snapshot["lifetime_rss_peak_kib"]
            if previous and value < previous[1]:
                anomalies.append(dict(side=side, earlier=previous[0], later=label,
                                      earlier_kib=previous[1], later_kib=value))
            previous = (label, value)
    metrics = {"operations_per_second": operations / wall, "wall_ns_per_operation": wall * 1e9 / operations,
               "cpu_ns_per_operation": total_cpu / operations,
               "client_cpu_ns_per_operation": m["client_cpu_ns"] / operations,
               "server_cpu_ns_per_operation": server_cpu / operations,
               "mean_cpu_cores": total_cpu / 1e9 / wall,
               "sampled_peak_rss_kib": m["total_sampled_peak"]["rss_kib"],
               "sampled_peak_pss_kib": m["total_sampled_peak"]["pss_kib"],
               "endpoint_rss_kib": m["client_after"]["rss_kib"] + (m["server_after"]["rss_kib"] if is_server else 0),
               "endpoint_pss_kib": m["client_after"]["pss_kib"] + (m["server_after"]["pss_kib"] if is_server else 0)}
    for field in (*QUANTILES, "p999_ns", "max_sampled_ns"):
        metrics[field] = m["latency"][field] if instrumented else None
    return {**task, "io_threads": c["io_threads"], "suite": suite, "index": row["index"],
            "operations": operations, "samples": samples, "hdr_buckets_checked": len(hdr["recorded_buckets"]),
            "operation_unit": ("generator_iteration" if c["engine"] == "generator" else
                               "command" if c["pipeline"] > 1 else "transaction" if c["workload"] == "tx2" else
                               "getdel_plus_set_pair" if c["workload"] == "churn" else "public_operation"),
            "latency_sample_unit": "batch_completion" if c["pipeline"] > 1 else "public_operation",
            "wall_started_unix": row["wall_started_unix"], "process_seconds": row["process_seconds"],
            "p999_eligible": instrumented and samples >= 100000, "elapsed_seconds": wall,
            "actual_mix": {k: m[k] for k in CLASSES}, "write_fraction": m["write_operations"] / operations,
            "read_fraction": m["read_operations"] / operations, "oracle": oracle,
            "clean_reopen_oracle": result.get("clean_reopen_oracle"),
            "automatic_aof_rewrite_disabled": rewrite_disabled, "metrics": metrics,
            "memory_anomalies": anomalies, "stdout_sha256": sha(row["stdout"].encode()),
            "stderr": row["stderr"], "worker_observations": m["workers"]}


def describe(values):
    return {"count": len(values), "median": statistics.median(values),
            "min": min(values), "max": max(values), "values": values}


def summaries(observations):
    grouped = defaultdict(list)
    paired = defaultdict(dict)
    for row in observations:
        group = tuple(row[k] for k in GROUP_FIELDS)
        grouped[(*group, row["engine"])].append(row)
        paired[(*group, row["rep"])][row["engine"]] = row
    aggregate = []
    for group, rows in sorted(grouped.items()):
        rows.sort(key=lambda r: r["rep"])
        aggregate.append({**dict(zip((*GROUP_FIELDS, "engine"), group)), "repetitions": [r["rep"] for r in rows],
                          "metrics": {field: describe([r["metrics"][field] for r in rows if r["metrics"][field] is not None])
                                      for field in rows[0]["metrics"] if any(r["metrics"][field] is not None for r in rows)}})
    ratios = defaultdict(list)
    for group, engines in sorted(paired.items()):
        for candidate, refs in (("nazo", ("baseline", "f7", "kevy", "redis", "valkey")),
                                ("valkey", ("redis",))):
            if candidate not in engines:
                continue
            for reference in refs:
                if reference not in engines:
                    continue
                a, b = engines[candidate], engines[reference]
                for metric, av in a["metrics"].items():
                    bv = b["metrics"][metric]
                    if av is None or bv is None or bv == 0 or metric == "p999_raw_ns":
                        continue
                    ratios[(*group[:-1], candidate, reference, metric)].append(
                        {"rep": group[-1], "candidate": av, "reference": bv, "ratio": av / bv,
                         "candidate_samples": a["samples"], "reference_samples": b["samples"]})
    ratio_summary = []
    for key, values in sorted(ratios.items()):
        values.sort(key=lambda r: r["rep"])
        series = [v["ratio"] for v in values]
        metric = key[-1]
        direction = ("descriptive" if metric in ("mean_cpu_cores", "client_cpu_ns_per_operation",
                                                 "server_cpu_ns_per_operation", "max_sampled_ns")
                     else "higher" if metric == "operations_per_second" else "lower")
        ratio_summary.append({**dict(zip((*GROUP_FIELDS, "candidate", "reference", "metric"), key)),
                              "median_ratio": statistics.median(series), "minimum_ratio": min(series), "maximum_ratio": max(series),
                              "pair_count": len(values), "missing_repetitions": sorted({0, 1, 2} - {v["rep"] for v in values}),
                              "ratio_below_one_count": sum(v < 1 for v in series),
                              "favorable_direction": direction,
                              "rounds": values})
    return aggregate, ratio_summary


def pipeline_io_ratios(observations):
    fields = tuple(k for k in GROUP_FIELDS if k != "io_threads") + ("engine",)
    paired = defaultdict(dict)
    for row in observations:
        if row["suite"] == "pipeline":
            paired[tuple(row[k] for k in fields) + (row["rep"],)][row["io_threads"]] = row
    series = defaultdict(list)
    for key, configs in sorted(paired.items()):
        if set(configs) != {1, 4}:
            continue
        for metric, value in configs[4]["metrics"].items():
            reference = configs[1]["metrics"][metric]
            if value is not None and reference not in (None, 0) and metric != "p999_raw_ns":
                series[key[:-1] + (metric,)].append(
                    {"rep": key[-1], "io_threads_4": value, "io_threads_1": reference, "ratio": value / reference})
    out = []
    for key, values in sorted(series.items()):
        values.sort(key=lambda v: v["rep"])
        ratios = [v["ratio"] for v in values]
        out.append({**dict(zip(fields + ("metric",), key)), "candidate_io_threads": 4, "reference_io_threads": 1,
                    "median_ratio": statistics.median(ratios), "minimum_ratio": min(ratios), "maximum_ratio": max(ratios),
                    "pair_count": len(values), "missing_repetitions": sorted({0, 1, 2} - {v["rep"] for v in values}),
                    "ratio_below_one_count": sum(r < 1 for r in ratios), "rounds": values})
    return out


def accounting(observations):
    """Keep distinct units explicit; never turn pipeline samples into commands."""
    engine = [r for r in observations if r["engine"] != "generator"]
    generator = [r for r in observations if r["engine"] == "generator"]
    pipeline = [r for r in observations if r["pipeline"] > 1]
    latency = [r for r in observations if r["phase"] == "latency"]
    return {
        "observations": len(observations), "engine_observations": len(engine), "generator_observations": len(generator),
        "throughput_observations": sum(r["phase"] == "throughput" for r in observations),
        "latency_observations": len(latency),
        "engine_timed_logical_operations": sum(r["operations"] for r in engine),
        "generator_iterations": sum(r["operations"] for r in generator),
        "pipeline_completed_commands_both_passes": sum(r["operations"] for r in pipeline),
        "pipeline_completed_batches_both_passes": sum(r["operations"] // r["pipeline"] for r in pipeline),
        "pipeline_latency_completed_commands": sum(r["operations"] for r in pipeline if r["phase"] == "latency"),
        "pipeline_latency_batch_samples": sum(r["samples"] for r in pipeline if r["phase"] == "latency"),
        "individual_public_operation_latency_samples": sum(r["samples"] for r in latency if r["pipeline"] == 1 and r["engine"] != "generator"),
        "generator_latency_samples": sum(r["samples"] for r in generator if r["phase"] == "latency"),
        "all_histogram_samples": sum(r["samples"] for r in latency),
        "eligible_p999_observations": sum(r["p999_eligible"] for r in latency),
        "ineligible_p999_observations": sum(not r["p999_eligible"] for r in latency),
    }


def verify_identity(directory, manifest, receipt, require_binaries):
    source = json.loads((directory / "source-receipt.json").read_text())
    assert all(receipt[k] == v for k, v in source.items())
    for name, expected in source["source_sha256"].items():
        assert digest(ROOT / name) == expected, f"source changed: {name}"
    qualification_path = HERE / "bench/qualification-final.json"
    build_path = HERE / "bench/build-final.json"
    assert digest(qualification_path) == source["qualification_sha256"]
    assert digest(build_path) == source["build_receipt_sha256"]
    q, build = json.loads(qualification_path.read_text()), json.loads(build_path.read_text())
    assert q["all_passed"] is True and q["expected_cases"] == len(q["cases"]) == 64
    assert all(case["exit"] == 0 and case["oracle"]["passed"] is True for case in q["cases"])
    expected_cases = [(e, w, "memory", 1, "verify") for e in ENGINES
                      for w in ("read", "miss", "write", "changing_write", "mixed50", "ttl_read", "churn", "tx2")]
    expected_cases += [(e, w, "durable", 1, "verify") for e in ("nazo", "kevy", *SERVERS)
                       for w in ("write", "changing_write")]
    expected_cases += [(e, w, "memory", 32, "verify") for e in SERVERS for w in ("read", "write")]
    expected_cases += [(e, "read", "memory", 1, "latency") for e in ("nazo", "kevy", *SERVERS)]
    actual_cases = [(r["case"]["engine"], r["case"]["workload"], r["case"]["mode"], r["case"]["pipeline"],
                     r["case"].get("pass_kind", "verify")) for r in q["cases"]]
    assert Counter(actual_cases) == Counter(expected_cases)
    for row in q["cases"]:
        if row["case"]["engine"] in SERVERS:
            assert row["effective_configuration"]["auto-aof-rewrite-percentage"] == "0"
        if row["case"]["mode"] == "durable":
            assert row["clean_reopen_oracle"]["passed"] is True
    assert build["qualification_exit"] == 0 and build["qualification_sha256"] == source["qualification_sha256"]
    assert build["source_before"] == build["source_after"] == q["input_sources"]
    assert all(source["source_sha256"][p] == h for p, h in q["input_sources"].items())
    assert q["binary_sha256"]["benchmark"] == source["elf_sha256"] == build["binary_sha256"]
    assert source["rustc"] == build["rustc"]
    assert source["server_sha256"] == {name: q["binary_sha256"][name] for name in SERVERS}
    binaries = {"benchmark": {"path": source["elf"], "sha256": source["elf_sha256"]}}
    for case in q["cases"]:
        engine = case["case"]["engine"]
        if engine in SERVERS:
            path = config_from_argv(case["argv"])["--server"]
            binaries[engine] = {"path": path, "sha256": source["server_sha256"][engine]}
    for record in binaries.values():
        path = Path(record["path"])
        record["available_and_verified"] = path.is_file()
        if path.is_file():
            assert digest(path) == record["sha256"], f"executable changed: {path}"
        elif require_binaries:
            raise AssertionError(f"original executable unavailable: {path}")
    assert manifest["affinity"] == [0, 1, 2, 3, 4]
    assert manifest["payload_bytes"] == 64 and manifest["warmup_seconds"] == 0.25
    return {"source_and_qualification_bindings_verified": True, "binaries": binaries,
            "source_sha256": source["source_sha256"], "elf_sha256": source["elf_sha256"]}


def inspect_suite(directory, require_binaries):
    errors, observations, retained_failures = [], [], []
    manifest = json.loads((directory / "manifest.json").read_text())
    suite = manifest["suite"]
    plan = manifest["runs"]
    expected = expected_plan(suite)
    assert Counter(map(plan_key, plan)) == Counter(map(plan_key, expected)), "matrix differs from the reviewed finite plan"
    assert [i["rep"] for i in plan] == sorted(i["rep"] for i in plan), "repeat blocks interleaved"
    receipt = json.loads((directory / "receipt.json").read_text())
    raw = gzip.decompress((directory / "runs.jsonl.gz").read_bytes())
    assert sha(raw) == receipt["runs_sha256"]
    identity = verify_identity(directory, manifest, receipt, require_binaries)
    rows = []
    for index, line in enumerate(raw.splitlines(), 1):
        try:
            rows.append(json.loads(line))
        except Exception as exc:
            errors.append({"row": index, "error": f"invalid retained JSON row: {exc}", "line_sha256": sha(line)})
            rows.append(None)
    if len(rows) != len(plan) or len(rows) != receipt["completed_rows"] or receipt["expected_rows"] != len(plan):
        errors.append({"error": "row/receipt/manifest counts differ", "rows": len(rows), "planned": len(plan)})
    if receipt.get("all_completed_commands_succeeded") is not True:
        errors.append({"error": "completion receipt does not assert all retained commands succeeded"})
    for i, row in enumerate(rows):
        try:
            assert row is not None and i < len(plan)
            assert row["index"] == i + 1
            assert row["argv"][0] == identity["binaries"]["benchmark"]["path"]
            if row["engine"] in SERVERS:
                assert config_from_argv(row["argv"])["--server"] == identity["binaries"][row["engine"]]["path"]
            if row["returncode"] != 0 or row["timed_out"]:
                retained_failures.append(row)
            checked = inspect_row(row, plan[i], suite)
            observations.append(checked)
        except Exception as exc:
            errors.append({"row": i + 1, "error": f"{type(exc).__name__}: {exc}"})
    return {"suite": suite, "directory": str(directory), "expected_rows": len(plan),
            "retained_rows": len(rows), "accepted_rows": len(observations), "errors": errors,
            "retained_failed_commands": retained_failures, "raw_rows_sha256": sha(raw),
            "identity": identity}, observations


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", action="append", type=Path,
                        help="repeat for individual completed suite directories; default is all five")
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--require-binaries", action="store_true")
    args = parser.parse_args()
    directories = args.directory or [HERE / "results" / suite for suite in SUITES]
    suite_reports, observations = [], []
    for directory in directories:
        try:
            report, checked = inspect_suite(directory.resolve(), args.require_binaries)
            suite_reports.append(report)
            observations.extend(checked)
        except Exception as exc:
            suite_reports.append({"directory": str(directory), "errors": [{"error": f"{type(exc).__name__}: {exc}"}]})
    aggregate, ratios = summaries(observations)
    accepted = bool(suite_reports) and all(not s["errors"] for s in suite_reports)
    included = [s["suite"] for s in suite_reports if "suite" in s]
    if len(included) != len(set(included)):
        accepted = False
    report = {"accepted": accepted, "review_type": "independent saved-data arithmetic/HDR/paired replay; no workload execution",
              "snapshot_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
              "verifier_sha256": digest(__file__), "suites": suite_reports,
              "complete_five_suite_campaign": accepted and set(included) == set(SUITES) and len(observations) == 564,
              "reviewed_observations": len(observations),
              "timed_logical_operations": sum(r["operations"] for r in observations),
              "latency_histograms_recomputed": sum(r["phase"] == "latency" for r in observations),
              "histogram_samples_recomputed": sum(r["samples"] for r in observations),
              "eligible_p999_observations": sum(r["p999_eligible"] for r in observations),
              "accounting": accounting(observations),
              "suite_accounting": [{"suite": suite, **accounting([r for r in observations if r["suite"] == suite])}
                                   for suite in SUITES if suite in included],
              "ineligible_p999_observations": [{k: r[k] for k in (*GROUP_FIELDS, "engine", "rep", "index", "samples")}
                                               for r in observations if r["phase"] == "latency" and not r["p999_eligible"]],
              "memory_anomalies_retained": [{"suite": r["suite"], "index": r["index"], "engine": r["engine"],
                                              "rep": r["rep"], "anomalies": r["memory_anomalies"]}
                                             for r in observations if r["memory_anomalies"]],
              "summaries": aggregate, "paired_engine_ratios": ratios,
              "pipeline_io_thread_ratios": pipeline_io_ratios(observations), "observations": observations,
              "limits": [
                  "Every retained successful observation is included; failures and malformed/incomplete evidence prevent acceptance.",
                  "The executable checks full final values and cumulative warmup effects; those values/histories are not exported for independent state replay.",
                  "Pairing means same repetition/configuration and input-generation rule; randomized hash seeds, operation counts and interleavings differ.",
                  "Rate and CPU per operation use the full phase, including harness/maintenance; per-operation latency times the public operation and excludes RNG/oracle bookkeeping.",
                  "Latency is closed-loop HDR-quantized service or whole-batch time; pipeline quantiles are never divided by batch depth.",
                  "P99.9 with fewer than 100000 observations remains unavailable; raw lower-count P99.9 is retained but not paired as an eligible result.",
                  "Server latency passes last 8 seconds versus 2 for memory embedded passes; maxima are not equal-observation-duration comparisons.",
                  "CPU and RSS/PSS cover the client plus direct owned server PID, not arbitrary descendants, page cache, stable media or a physical host reservation.",
                  "Durable append-only writes and clean reopen do not independently prove sync-before-ACK, crash atomicity, power-loss survival or equal error-publication contracts.",
                  "Ratios are computed within each repetition before taking the median; no ratio of independent medians substitutes for paired results.",
                  "Summaries of three run quantiles are not pooled operation percentiles or statistical-significance claims.",
                  "Generator cost is reported and never subtracted; tuning/pipeline scenarios remain separate from the primary configuration.",
              ]}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, separators=(",", ":"), allow_nan=False) + "\n")
    print(json.dumps({k: report[k] for k in ("accepted", "complete_five_suite_campaign", "reviewed_observations",
                                           "latency_histograms_recomputed", "histogram_samples_recomputed",
                                           "eligible_p999_observations")}))
    if not accepted:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
