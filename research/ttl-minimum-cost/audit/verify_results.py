#!/usr/bin/env python3
"""Independent, read-only TTL campaign audit. Does not import either runner.

Usage from the repository root:
  python3 research/ttl-minimum-cost/audit/verify_results.py
  python3 research/ttl-minimum-cost/audit/verify_results.py --allow-incomplete

The optional --trace-checks pass additionally replays the deterministic return
traces in Python. Run it after measurements finish: it does substantial CPU work.
No benchmark, build, source mutation, summary rewrite, or outlier filtering occurs.
"""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import csv
from functools import lru_cache
import gzip
import hashlib
import json
import math
from pathlib import Path
import random
import statistics
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]
RESULTS = ROOT / "research/ttl-minimum-cost/results"
MASK = (1 << 64) - 1
SEED = 0x4D595DF4D0F33173
TARGET = 0x936821E547AC19BD
FAR = 1 << 34
KINDS = ("read", "renew", "put", "sweep")
FULL_KEYS = ("mode", "engine", "workload", "keys", "shards", "threads", "ops", "phase")
CONTROL_KEYS = ("engine", "workload", "keys", "requested_ops", "phase")
EXTERNAL_KEYS = ("engine", "work", "keys", "payload_bytes", "ops", "phase")
EXTERNAL_TRACE_SEED = 0x61C8345FE009BA3D


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def same_number(actual, expected, where):
    require(isinstance(actual, (int, float)) and math.isfinite(actual), f"{where}: nonfinite {actual}")
    require(math.isclose(actual, expected, rel_tol=1e-12, abs_tol=1e-8),
            f"{where}: {actual} != {expected}")


def git_blob(commit, name):
    return subprocess.check_output(["git", "show", f"{commit}:{name}"], cwd=ROOT, stderr=subprocess.PIPE)


def shuffled(configs, params):
    rng = random.Random(params["order_seed"])
    tasks = []
    for repeat in range(params["repeats"]):
        batch = [{**row, "repeat": repeat} for row in configs]
        rng.shuffle(batch)
        tasks.extend(batch)
    return [{**row, "ordinal": i} for i, row in enumerate(tasks)]


def full_plan(p):
    configurations = []

    def add(mode, engines, work, n, shards=256, threads=1, ops=None, tails=True):
        for phase in (("throughput", "latency") if tails else ("throughput",)):
            count = p["tail_ops"] if phase == "latency" else (p["throughput_ops"] if ops is None else ops)
            for engine in engines:
                configurations.append(dict(mode=mode, engine=engine, workload=work, keys=n,
                                           shards=shards, threads=threads, ops=count, phase=phase))

    if p["suite"] in ("all", "native"):
        for work in ("read", "ttl-read", "overwrite", "tx2", "ttl-tx2", "mixed-ttl-tx2",
                     "renew", "no-ttl-sweep", "no-due-sweep", "zero-sweep"):
            add("native", ("baseline", "f7", "candidate"), work, p["keys"])
        for shards in (16, 256):
            add("native", ("baseline", "f7", "candidate"), "sparse-expire", p["keys"],
                shards=shards, ops=p["sparse_cycles"])
            add("native", ("baseline", "f7", "candidate"), "dense-expire", p["dense_keys"],
                shards=shards, ops=p["dense_cycles"], tails=False)
        for work in ("renew64", "renew4096", "cancel-rearm4096"):
            add("payload", ("baseline", "f7", "candidate"), work, 8192)
    if p["suite"] in ("all", "bytes"):
        for threads in (1, 4):
            for work in ("read", "mixed50", "ttl-read"):
                add("bytes", ("f7", "candidate", "kevy"), work, p["keys"], threads=threads)
    if p["suite"] in ("all", "life"):
        for work, n in (("owned64", p["life_keys"]), ("inline4096", p["inline_keys"])):
            add("life", ("f7", "candidate"), work, n, ops=1, tails=False)
    if p["suite"] == "c2":
        engines = ("f7", "c1", "candidate")
        for work in ("read", "ttl-read", "tx2", "ttl-tx2", "mixed-ttl-tx2", "tx8-read", "tx32-read",
                     "ttl-tx32-read", "no-ttl-sweep", "no-due-sweep", "sparse-expire"):
            add("native", engines, work, p["keys"], ops=p["sparse_cycles"] if work == "sparse-expire" else p["throughput_ops"])
        for work in ("no-ttl-sweep", "no-due-sweep"):
            add("native", engines, work, p["keys"], shards=16)
        add("native", engines, "zero-sweep", p["keys"], tails=False)
        add("native", engines, "dense-expire", p["dense_keys"], ops=p["dense_cycles"], tails=False)
        for work in ("renew4096", "cancel-rearm4096"):
            add("payload", engines, work, 8192)
        for work in ("read", "mixed50", "ttl-read"):
            add("bytes", ("f7", "candidate", "kevy"), work, p["keys"], threads=4)
        add("life", ("f7", "candidate"), "owned64", p["life_keys"], ops=1, tails=False)
    return shuffled(configurations, p)


def controls_plan(p):
    configurations = []
    for work in ("no-ttl", "sparse", "burst", "renew-min", "renew-far", "cancel"):
        for engine in ("direct", "heap", "wheel"):
            for phase in ("throughput", "latency"):
                configurations.append(dict(engine=engine, workload=work, keys=p["keys"],
                                           requested_ops=p["ops"], phase=phase))
    if not p["skip_large"]:
        for work in ("sparse", "renew-min", "burst"):
            for engine in ("direct", "heap", "wheel"):
                configurations.append(dict(engine=engine, workload=work, keys=p["large_keys"],
                                           requested_ops=p["large_ops"], phase="throughput"))
    return shuffled(configurations, p)


def external_plan(p):
    configurations = []
    for engine in ("f7", "candidate", "kevy"):
        for size in (64, 4096):
            for work in ("renew", "cancel-rearm", "ttl-query"):
                for phase in ("throughput", "latency"):
                    configurations.append(dict(engine=engine, work=work, keys=p["keys"], payload_bytes=size,
                        ops=p["latency_ops"] if phase == "latency" else p["throughput_ops"], phase=phase))
    return shuffled(configurations, p)


def get(value, path):
    for name in path:
        if not isinstance(value, dict):
            return None
        value = value.get(name)
    return value


def check_distribution(stats, bins, expected_n, label, totals):
    if expected_n == 0:
        require(stats is None and not bins, f"{label}: empty distribution not null")
        return Counter()
    require(stats is not None and bins, f"{label}: missing distribution")
    previous = -1
    count = 0
    for value, frequency in bins:
        require(isinstance(value, int) and value > previous and isinstance(frequency, int) and frequency > 0,
                f"{label}: invalid or unordered exact histogram")
        previous = value
        count += frequency
    require(count == expected_n == stats["samples"], f"{label}: sample total")
    for key, numerator, denominator in (("p50_ns", 1, 2), ("p95_ns", 95, 100),
                                        ("p99_ns", 99, 100), ("p999_ns", 999, 1000)):
        if key == "p999_ns" and count < 100_000:
            require(stats[key] is None, f"{label}: P99.9 claimed below 100000 samples")
            continue
        rank = (count * numerator + denominator - 1) // denominator
        cumulative = 0
        for value, frequency in bins:
            cumulative += frequency
            if cumulative >= rank:
                require(stats[key] == value, f"{label}: {key} {stats[key]} != nearest rank {value}")
                break
    require(stats["max_ns"] == bins[-1][0], f"{label}: max")
    totals["distributions_checked"] += 1
    totals["histogram_bins_checked"] += len(bins)
    return Counter(dict(bins))


def check_arithmetic(measured, count, label):
    require(measured["operations"] == count > 0, f"{label}: operation count")
    wall, cpu = measured["elapsed_ns"], measured["process_cpu_ns"]
    require(isinstance(wall, int) and wall > 0, f"{label}: elapsed")
    require(isinstance(cpu, int) and cpu > 0, f"{label}: CPU time")
    same_number(measured["ns_per_operation"], wall / count, f"{label}/ns_per_operation")
    same_number(measured["operations_per_second"], count * 1e9 / wall, f"{label}/operations_per_second")
    same_number(measured["cpu_ns_per_operation"], cpu / count, f"{label}/cpu_ns_per_operation")


def step(state):
    state ^= (state << 13) & MASK
    state ^= state >> 7
    return (state ^ ((state << 17) & MASK)) & MASK


@lru_cache(maxsize=None)
def full_trace(n, count, seed):
    """Independent checksum reductions, plus actual distinct overwrite keys."""
    rng = seed
    total = pairs = overwrite = inspect = odd_inspect = group8 = group32 = 0
    even_keys = set()
    for ordinal in range(count):
        rng = step(rng)
        k = rng & (n - 1)
        total += k + 1
        pairs += 2 * (k & ~1) + 3
        overwrite += k ^ TARGET
        group8 += 8 * (k & ~7) + 36
        group32 += 32 * (k & ~31) + 528
        value = 64 + (k * 131 & 255) + ((k * 131 + 63 * 17) & 255)
        inspect += value
        if ordinal % 2:
            odd_inspect += value
        else:
            even_keys.add(k)
    return tuple(x & MASK for x in (total, pairs, overwrite, inspect, odd_inspect)) + (even_keys, group8 & MASK, group32 & MASK)


def full_row(task, observation, totals, trace_checks):
    label = f"row {task['ordinal']}"
    for name in ("mode", "engine", "workload", "keys", "shards", "threads", "phase"):
        require(observation[name] == task[name], f"{label}: {name}")
    require(observation["ops_per_worker"] == task["ops"], f"{label}: ops_per_worker")
    require(observation["trace_seed"] == SEED, f"{label}: trace seed")
    r = observation["result"]
    n, count, work = task["keys"], task["ops"], task["workload"]
    if task["mode"] == "life":
        require(r["created"] == r["dropped"] == r["verified_values"] == n * 2,
                f"{label}: actual native destruction counts")
        expected_stages = [("insert_n", n), ("grow_n_to_2n", n), ("remove_and_drop_2n", 2 * n), ("drop_empty_store", 0)]
        require([(x["phase"], x["objects"]) for x in r["stages"]] == expected_stages,
                f"{label}: lifecycle stage coverage")
        require(all(s["elapsed_ns"] > 0 and s["process_cpu_ns"] > 0 for s in r["stages"]),
                f"{label}: lifecycle timing")
        totals["lifecycle_rows"] += 1
        return
    m = r["measurement"]
    total_count = count * task["threads"]
    check_arithmetic(m, total_count, label)
    totals["measured_operations"] += total_count
    require(r["verified_keys"] == n, f"{label}: declared-key verification")
    if task["phase"] == "latency":
        bins = check_distribution(m["latency"], m["latency"]["histogram"], total_count, label, totals)
        totals["latency_observations"] += total_count
    else:
        require(m["latency"] is None, f"{label}: throughput contains latency")
        bins = Counter()
    if task["mode"] == "bytes":
        require(r["verified_payload_bytes"] == n * 64, f"{label}: byte payload coverage")
        workers = m["workers"]
        require([w["worker"] for w in workers] == list(range(task["threads"])), f"{label}: worker IDs")
        merged = Counter()
        written = set()
        for worker in workers:
            ident = worker["worker"]
            expected_writes = (count + 1) // 2 if work == "mixed50" else 0
            require(worker["writes"] == expected_writes and worker["reads"] == count - expected_writes,
                    f"{label}: worker read/write counts")
            require(0 < worker["elapsed_ns"] <= m["elapsed_ns"], f"{label}: worker wall interval")
            if task["phase"] == "latency":
                wh = check_distribution(worker["latency"], worker["latency"]["histogram"], count,
                                        f"{label}/worker {ident}", totals)
                require(sum(x * c for x, c in wh.items()) <= worker["elapsed_ns"], f"{label}: worker latency exceeds wall")
                merged.update(wh)
            else:
                require(worker["latency"] is None, f"{label}: worker throughput contains latency")
            if trace_checks:
                values = full_trace(n, count, (SEED + ident * 0x9E3779B9) & MASK)
                require(worker["checksum"] == values[4 if work == "mixed50" else 3], f"{label}: independent byte trace checksum")
                if work == "mixed50":
                    written.update(values[5])
        require(merged == bins, f"{label}: aggregate histogram differs from exact worker union")
        totals["worker_histogram_unions"] += task["phase"] == "latency"
        if trace_checks:
            require(r["changed_keys"] == len(written), f"{label}: independent distinct written-key count")
    else:
        if bins:
            require(sum(x * c for x, c in bins.items()) <= m["elapsed_ns"], f"{label}: latency exceeds wall")
        if task["mode"] == "native":
            require(m["checksum"] == r["expected_checksum"], f"{label}: child return oracle")
            require(r["verified_residents"] == n, f"{label}: native residency")
            warmup = 1 if work == "dense-expire" else min(1000, count)
            require(r["warmup_operations"] == warmup, f"{label}: warmup")
            if work in ("no-ttl-sweep", "no-due-sweep", "dense-expire", "zero-sweep"):
                expected_examined = n * (count + warmup) if work == "dense-expire" else 0
                require(r["examined_including_warmup"] == expected_examined, f"{label}: sweep examined count")
        else:
            payload_bytes = 64 if work == "renew64" else 4096
            require(r["verified_payload_bytes"] == n * payload_bytes, f"{label}: native payload coverage")
            require(r["api_calls_per_operation"] == (2 if work == "cancel-rearm4096" else 1),
                    f"{label}: renewal/cancel operation unit")
        if trace_checks:
            if work in ("no-ttl-sweep", "no-due-sweep", "zero-sweep"):
                expected = 0
            elif work == "dense-expire":
                expected = n * count
            else:
                trace = full_trace(n, count, SEED)
                which = 2 if work == "overwrite" else 1 if work in ("tx2", "ttl-tx2", "mixed-ttl-tx2") else (
                    6 if work == "tx8-read" else 7 if work in ("tx32-read", "ttl-tx32-read") else 0)
                expected = trace[which]
            require(m["checksum"] == expected, f"{label}: independent native/payload trace checksum")


def controls_counts(work, n, requested):
    width = {"no-ttl": 512, "sparse": 4, "burst": 2 * n + 1, "renew-min": 2,
             "renew-far": 512, "cancel": 513}[work]
    cycles = (requested + width - 1) // width
    per_cycle = {"no-ttl": (447, 64, 0, 1), "sparse": (1, 1, 1, 1), "burst": (0, n, n, 1),
                 "renew-min": (0, 1, 0, 1), "renew-far": (0, 511, 0, 1), "cancel": (256, 256, 0, 1)}[work]
    counts = {kind: cycles * x for kind, x in zip(KINDS, per_cycle)}
    counts["sweep"] += 1
    removed = {"no-ttl": 0, "sparse": cycles, "burst": cycles * n,
               "renew-min": n, "renew-far": n, "cancel": n}[work]
    direct_examined = {"no-ttl": 0, "sparse": cycles * n, "burst": cycles * n,
                       "renew-min": (cycles + 1) * n, "renew-far": n, "cancel": n}[work]
    return cycles, counts, removed, direct_examined


@lru_cache(maxsize=None)
def controls_checksum(work, n, requested):
    """Replay return values of these fully specified live-key cycles, not the index."""
    cycles, _, _, _ = controls_counts(work, n, requested)
    state, checksum = TARGET, 0

    def add(value):
        nonlocal checksum
        checksum = (((checksum << 7) | (checksum >> 57)) + value) & MASK

    for _ in range(cycles):
        state = step(state)  # Every cycle consumes the initial target, even if unused.
        i = state % n
        if work == "no-ttl":
            for j in range(511):
                state = step(state)
                add(1 if j % 8 == 0 else state % n + 1)
            add(0)
        elif work == "sparse":
            for value in (1, i + 1, 1, 0):
                add(value)
        elif work == "burst":
            for _ in range(n):
                add(1)
            add(n)
            for _ in range(n):
                add(0)
        elif work == "renew-min":
            add(1)
            add(0)
        elif work == "renew-far":
            for _ in range(511):
                state = step(state)
                add(1)
            add(0)
        elif work == "cancel":
            for _ in range(128):
                state = step(state)
                for value in (1, state % n + 1, 1, state % n + 1):
                    add(value)
            add(0)
    add(0 if work in ("no-ttl", "sparse", "burst") else n)
    return checksum


def controls_row(task, observation, totals, trace_checks):
    label = f"row {task['ordinal']}"
    for key, field in (("engine", "engine"), ("workload", "work"), ("keys", "keys"),
                       ("requested_ops", "requested_operations"), ("phase", "phase")):
        require(observation[field] == task[key], f"{label}: {field}")
    cycles, counts, removed, direct_examined = controls_counts(task["workload"], task["keys"], task["requested_ops"])
    require(observation["operation_counts"] == counts, f"{label}: complete-cycle operation mix")
    count = sum(counts.values())
    check_arithmetic(observation, count, label)
    totals["measured_operations"] += count
    require(observation["oracle"].startswith("passed:"), f"{label}: child oracle")
    require(observation["final_residents"] == (task["keys"] if task["workload"] in ("no-ttl", "sparse", "burst") else 0),
            f"{label}: final resident count")
    require(observation["reclaim"]["removed"] == removed, f"{label}: exact physical removal count")
    require(observation["reclaim"]["examined"] == (direct_examined if task["engine"] == "direct" else removed),
            f"{label}: exact examination count")
    require(observation["final_index"]["auxiliary_active"] == 0, f"{label}: final outstanding timers")
    for stage in ("initial_index", "final_index"):
        require(observation[stage].get("stale_timers", 0) == 0, f"{label}: stale timer nodes")
    require(FAR + count < 1 << 36, f"{label}: logical-time wheel range")
    if task["phase"] == "latency":
        merged = Counter()
        for kind in KINDS:
            merged.update(check_distribution(observation["latency_by_kind"][kind], observation["histograms_ns"][kind],
                                             counts[kind], f"{label}/{kind}", totals))
        check_distribution(observation["latency"], sorted(merged.items()), count, label, totals)
        require(sum(x * c for x, c in merged.items()) <= observation["elapsed_ns"], f"{label}: latency exceeds wall")
        totals["operation_kind_histogram_unions"] += 1
        totals["latency_observations"] += count
    else:
        require(observation["latency"] is None, f"{label}: throughput latency")
        require(all(observation["latency_by_kind"][k] is None and observation["histograms_ns"][k] == [] for k in KINDS),
                f"{label}: throughput kind latency")
    if trace_checks:
        require(observation["checksum"] == controls_checksum(task["workload"], task["keys"], task["requested_ops"]),
                f"{label}: independent full-trace return checksum")


def external_row(task, observation, totals):
    label = f"row {task['ordinal']}"
    for name in ("engine", "work", "keys", "payload_bytes", "phase"):
        require(observation[name] == task[name], f"{label}: {name}")
    count = task["ops"]
    query = task["work"] == "ttl-query"
    calls = 2 if task["work"] == "cancel-rearm" else 1
    require(observation["threads"] == 1 and observation["shards"] == 256, f"{label}: topology")
    require(observation["trace_seed"] == EXTERNAL_TRACE_SEED, f"{label}: trace seed")
    require(observation["ttl_seconds"] == 3600, f"{label}: TTL duration")
    expected_counts = dict(api_calls_per_action=calls, paid_api_calls=count * calls,
        valid_returns=count * calls, true_returns=0 if query else count * calls,
        finite_query_returns=count if query else 0, ttl_query_calls=count if query else 0,
        relative_ttl_calls=0 if query else count,
        caller_instant_now_calls=0 if task["engine"] == "kevy" else count,
        warmup_actions=8192, warmup_api_calls=8192 * calls, setup_api_calls=task["keys"])
    for name, expected in expected_counts.items():
        require(observation[name] == expected, f"{label}: public-call accounting {name}")
    check_arithmetic(observation, count, label)
    require(observation["setup_ns"] > 0 and observation["destruction_ns"] > 0, f"{label}: stage timings")
    oracle = observation["oracle"]
    require(oracle["result"] == "passed", f"{label}: final oracle")
    require(oracle["keys_checked"] == task["keys"], f"{label}: exact key coverage")
    require(oracle["payload_bytes_checked"] == task["keys"] * task["payload_bytes"], f"{label}: exact payload coverage")
    require(oracle["expired_events"] == 0, f"{label}: undrained expiration events")
    require(oracle["all_final_deadlines"] == "live and finite", f"{label}: final deadline category")
    require(oracle["all_bool_returns"] == (None if query else "true"), f"{label}: boolean contract")
    require(oracle["all_query_returns"] == ("remaining milliseconds in (0, 3600000]" if query else None),
            f"{label}: query return contract")
    minimum, maximum = oracle["minimum_remaining_ttl_ms"], oracle["maximum_remaining_ttl_ms"]
    # Native verification checks positive nanosecond duration before flooring;
    # a finite remaining time below one millisecond legitimately reports zero.
    require(isinstance(minimum, int) and isinstance(maximum, int) and 0 <= minimum <= maximum <= 3_600_000,
            f"{label}: final remaining whole milliseconds")
    destruction = observation["destruction"]
    if task["engine"] == "kevy":
        require(destruction["additional_api_calls"] == 2 and destruction["drained_events"] == 0,
                f"{label}: public flush/drop accounting")
        require(destruction["native_payload_drop"] == "synchronous public flushall before Store drop",
                f"{label}: payload destruction endpoint")
    else:
        require(destruction["additional_api_calls"] == 0 and destruction["native_payload_drop"] == "synchronous Store destruction",
                f"{label}: native destruction endpoint")
    totals["measured_operations"] += count
    totals["measured_public_api_calls"] += count * calls
    totals["measured_true_returns"] += observation["true_returns"]
    totals["measured_finite_query_returns"] += observation["finite_query_returns"]
    if task["phase"] == "latency":
        bins = check_distribution(observation["latency"], observation["latency"]["histogram"], count, label, totals)
        require(sum(x * c for x, c in bins.items()) <= observation["elapsed_ns"], f"{label}: sampled action time exceeds wall interval")
        totals["latency_observations"] += count
    else:
        require(observation["latency"] is None, f"{label}: throughput contains latency instrumentation")


def metric_paths(full, external=False):
    if full:
        metrics = {k: ("measurement", k) for k in ("operations_per_second", "ns_per_operation", "cpu_ns_per_operation")}
        metrics.update({k: ("measurement", "latency", k) for k in ("p95_ns", "p99_ns", "p999_ns")})
        metrics.update({"populated_rss_kib": ("memory_populated", "rss_kib"),
                        "populated_pss_kib": ("memory_populated", "pss_kib"),
                        "after_rss_kib": ("measurement", "after", "rss_kib"),
                        "after_pss_kib": ("measurement", "after", "pss_kib"),
                        "lifetime_rss_peak_kib": ("measurement", "after", "lifetime_rss_peak_kib")})
        return metrics
    if external:
        metrics = {k: (k,) for k in ("operations_per_second", "ns_per_operation", "cpu_ns_per_operation",
            "elapsed_ns", "process_cpu_ns", "setup_ns", "destruction_ns", "paid_api_calls", "true_returns", "finite_query_returns")}
        metrics.update({k: ("latency", k) for k in ("p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns", "samples")})
        for stage in ("baseline", "populated", "completed", "post_drop"):
            for name in ("rss_kib", "pss_kib", "lifetime_rss_peak_kib"):
                metrics[f"{stage}_{name}"] = ("memory", stage, name)
        return metrics
    metrics = {k: (k,) for k in ("operations", "elapsed_ns", "process_cpu_ns", "ns_per_operation", "operations_per_second",
                                "cpu_ns_per_operation", "setup_ns", "drop_ns", "final_residents", "final_map_capacity")}
    for name in ("p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns", "samples"):
        metrics[name] = ("latency", name)
        for kind in KINDS:
            metrics[f"{kind}_{name}"] = ("latency_by_kind", kind, name)
    for stage in ("baseline", "populated", "completed", "post_drop"):
        for name in ("rss_kib", "pss_kib", "lifetime_rss_peak_kib"):
            metrics[f"{stage}_{name}"] = ("memory", stage, name)
    for stage in ("initial_index", "final_index"):
        for name in ("auxiliary_active", "auxiliary_capacity", "node_capacity", "free_capacity", "heap_capacity",
                     "node_bytes", "record_bytes", "index_struct_bytes", "stale_timers"):
            metrics[f"{stage}_{name}"] = (stage, name)
    for name in ("removed", "examined"):
        metrics[f"reclaim_{name}"] = ("reclaim", name)
    for kind in KINDS:
        metrics[f"count_{kind}"] = ("operation_counts", kind)
    return metrics


def check_summary(path, rows, full, external=False):
    keys = FULL_KEYS if full else EXTERNAL_KEYS if external else CONTROL_KEYS
    samples = defaultdict(list)
    for row in rows:
        group = tuple(str(row["task"][k]) for k in keys)
        r = row["observation"]["result"] if full else row["observation"]
        for name, field in metric_paths(full, external).items():
            value = get(r, field)
            if value is not None:
                samples[group + (name,)].append(value)
        if full and row["task"]["mode"] == "life":
            for stage in r["stages"]:
                values = {k: stage[k] for k in ("elapsed_ns", "process_cpu_ns")}
                values.update(stage["memory"])
                for name, value in values.items():
                    if value is not None:
                        samples[group + (f"{stage['phase']}_{name}",)].append(value)
    observed = {}
    with path.open(newline="") as stream:
        for row in csv.DictReader(stream):
            key = tuple(row[k] for k in keys) + (row["metric"],)
            require(key not in observed, f"duplicate summary row: {key}")
            observed[key] = row
    require(observed.keys() == samples.keys(), f"summary missing/excess rows: {samples.keys() - observed.keys()} / {observed.keys() - samples.keys()}")
    for key, values in samples.items():
        out = observed[key]
        require(int(out["n"]) == len(values), f"{key}: summary repeat count")
        for field, value in (("min", min(values)), ("median", statistics.median(values)), ("max", max(values))):
            same_number(float(out[field]), value, f"{key}/{field}")
    return len(samples)


def audit(folder, allow_incomplete, trace_checks):
    manifest_bytes = (folder / "manifest.json").read_bytes()
    manifest = json.loads(manifest_bytes)
    full = "baseline_commit" in manifest
    external = not full and "f7_commit" in manifest
    p = manifest["parameters"]
    plan = full_plan(p) if full else external_plan(p) if external else controls_plan(p)
    require(manifest["tasks"] == plan, "manifest differs from independently reconstructed complete shuffled plan")
    require(manifest["expected_rows"] == len(plan), "manifest planned-row count")
    require(p["repeats"] == 3 and p["smoke"] is False and p["plan_only"] is False, "formal campaign parameters")
    require("release: 1.100.0\n" in manifest["rustc"], "wrong Rust toolchain")
    require(not (folder / "failure.json").exists(), "campaign has a preserved failure; do not claim completion")
    build_bytes = (folder / "build-receipt.json").read_bytes()
    build = json.loads(build_bytes)
    require(sha(build_bytes) == manifest["build_receipt_sha256"], "build-receipt hash")
    require(build["source_before"] == build["source_after"] == manifest["source_sha256"], "source binding before/after build")
    require(build["binary_sha256"] == manifest["binary_sha256"], "build/manifest ELF binding")
    require(all(x in build["argv"] for x in ("+1.100.0", "--release", "--locked", "--offline")), "build flags")
    require(sha((folder / "build.log").read_bytes()) == build["build_log_sha256"], "build-log hash")
    current_changed = []
    source_not_in_campaign_commit = []
    later_committed_sources = {}
    for name, digest in manifest["source_sha256"].items():
        try:
            frozen_source = git_blob(manifest["git_head"], name)
        except subprocess.CalledProcessError:
            # A file frozen by byte SHA can have been untracked at build time.
            # Expose that provenance limit rather than pretending HEAD contains it.
            frozen_source = (ROOT / name).read_bytes()
            source_not_in_campaign_commit.append(name)
            try:
                current_head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
                committed_later = git_blob(current_head, name)
                if sha(committed_later) == digest:
                    later_committed_sources[name] = dict(commit=current_head,
                        git_blob=hashlib.sha1(f"blob {len(committed_later)}\0".encode() + committed_later).hexdigest())
            except subprocess.CalledProcessError:
                pass
        require(sha(frozen_source) == digest, f"immutable git/current uncommitted source mismatch: {name}")
        if not (ROOT / name).exists() or sha((ROOT / name).read_bytes()) != digest:
            current_changed.append(name)
    if full:
        snapshots = ((manifest["baseline_commit"], "research/42-baseline-round7/baseline_store.rs"),
                     ("ac8f72426d1563c524b933df5c50b9980f461033", "research/ttl-minimum-cost/f7_store.rs"))
        if "research/ttl-minimum-cost/c1_store.rs" in manifest["source_sha256"]:
            snapshots += (("7eb44e102a1e58f635c2f2cd539dae6bbca9cd10", "research/ttl-minimum-cost/c1_store.rs"),)
        for commit, snapshot in snapshots:
            require(sha(git_blob(commit, "src/store.rs")) == manifest["source_sha256"][snapshot], f"frozen comparator {snapshot}")
    elif external:
        require(manifest["kevy_version"] == "7.0.0", "unreviewed external competitor version")
        require(sha(git_blob(manifest["f7_commit"], "src/store.rs")) == manifest["source_sha256"]["research/ttl-minimum-cost/f7_store.rs"],
                "external frozen F7 comparator")
        require(manifest["source_sha256"]["src/store.rs"] == "3d13ca99fc29129b875f628bd339b02075389a9c5920913beb959d6d76055a31",
                "external candidate differs from reviewed final native source")
        require(manifest["source_sha256"]["src/durable.rs"] == "c0903e0069c1342e9cd12eace59e5051f9d2274727f88f78adeef6737667186e",
                "external candidate differs from reviewed final durable source")
    else:
        vendor = manifest["vendor"]
        for item in vendor["files"]:
            data = git_blob(manifest["git_head"], "research/ttl-minimum-cost/controls/src/time/wheel/" + item["name"])
            require(len(data) == item["bytes"] and sha(data) == item["sha256"], f"vendor {item['name']}: SHA/length")
            require(hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest() == item["git_blob"], f"vendor {item['name']}: original git blob")
    raw_path, gzip_path = folder / "runs.jsonl", folder / "runs.jsonl.gz"
    raw = raw_path.read_bytes() if raw_path.exists() else gzip.decompress(gzip_path.read_bytes())
    receipt_path = folder / "receipt.json"
    complete = receipt_path.exists()
    require(complete or allow_incomplete, "completion receipt absent (use --allow-incomplete for provisional row checks)")
    if not raw.endswith(b"\n"):
        require(not complete, "complete campaign has a truncated final row")
        raw = raw[:raw.rfind(b"\n") + 1]
    rows = [json.loads(line) for line in raw.splitlines()]
    require(len(rows) <= len(plan), "too many rows")
    totals = Counter()
    trace_agreement = {}
    stdout_reproduced = 0
    for task, row in zip(plan, rows):
        require(row["task"] == task, f"row {task['ordinal']}: missing, duplicated, reordered, or substituted task")
        expected_argv = ["taskset", "-c", p["cpus"], manifest["binary"]]
        fields = FULL_KEYS if full else EXTERNAL_KEYS if external else ("engine", "workload", "keys", "requested_ops", "phase")
        expected_argv += [str(task[k]) for k in fields]
        require(row["argv"] == expected_argv, f"row {task['ordinal']}: argv")
        require(not row["stderr"], f"row {task['ordinal']}: unexpected stderr")
        if full:
            full_row(task, row["observation"], totals, trace_checks)
            r = row["observation"]["result"]
            if task["mode"] == "bytes":
                semantic = ([w["checksum"] for w in r["measurement"]["workers"]], r["changed_keys"])
            elif task["mode"] == "life":
                semantic = (r["created"], r["dropped"], r["verified_values"])
            else:
                semantic = (r["measurement"]["checksum"], r["verified_keys"])
            identity = tuple(task[k] for k in ("mode", "workload", "keys", "threads", "ops"))
        elif external:
            external_row(task, row["observation"], totals)
            obs = row["observation"]
            semantic = (obs["operations"], obs["paid_api_calls"], obs["valid_returns"], obs["true_returns"],
                        obs["finite_query_returns"], obs["oracle"]["keys_checked"], obs["oracle"]["expired_events"])
            identity = tuple(task[k] for k in ("work", "keys", "payload_bytes", "ops"))
        else:
            controls_row(task, row["observation"], totals, trace_checks)
            obs = row["observation"]
            semantic = (obs["checksum"], obs["operations"], obs["operation_counts"], obs["final_residents"], obs["reclaim"]["removed"])
            identity = tuple(task[k] for k in ("workload", "keys", "requested_ops"))
        if not full:
            require(row["started_utc"] <= row["completed_utc"], "reversed child timestamps")
            # Rust and Python can serialize the same f64 with distinct shortest
            # spellings. Raw stdout is not separately archived; do not require
            # reserialization to prove a byte hash when it cannot do so.
            serialized = (json.dumps(obs, separators=(",", ":"), ensure_ascii=False) + "\n").encode()
            stdout_reproduced += sha(serialized) == row["stdout_sha256"]
        if identity in trace_agreement:
            require(trace_agreement[identity] == semantic, f"equivalent trace return/state disagreement: {identity}")
        else:
            trace_agreement[identity] = semantic
    summary_rows = 0
    if complete:
        receipt = json.loads(receipt_path.read_bytes())
        require(receipt.get("status", "complete") == "complete", "receipt reports incomplete/failed campaign")
        require(len(rows) == len(plan) == receipt["completed_rows"] == receipt["expected_rows"], "incomplete receipt")
        require(receipt["source_unchanged"] is True, "source freeze receipt")
        require(receipt["binary_sha256"] == manifest["binary_sha256"], "receipt ELF hash")
        require(sha(raw) == receipt["runs_sha256"], "raw/decompressed JSONL hash")
        require(sha((folder / "summary.csv").read_bytes()) == receipt["summary_sha256"], "summary hash")
        if "runs_gzip_sha256" in receipt:
            archive = gzip_path.read_bytes()
            require(sha(archive) == receipt["runs_gzip_sha256"], "gzip hash")
            require(gzip.decompress(archive) == raw, "gzip content differs from raw rows")
            require(len(raw) == receipt["runs_raw_bytes"] and len(archive) == receipt["runs_gzip_bytes"], "archive sizes")
        if external:
            require(receipt["verified_rows"] == len(rows), "external verified row count")
        summary_rows = check_summary(folder / "summary.csv", rows, full, external)
    binary = Path(manifest["binary"])
    return dict(campaign=folder.name, status="PASS" if complete else "PROVISIONAL_PASS",
                audit_scope="source/artifact identity, counters, oracle records, histogram and summary arithmetic",
                causal_performance_validated=False,
                coordination_caveat=("Early shared-guest observations: overlap with unlocked #51 preflight or P8 prefix is not excluded; holding our lock did not prove mutual exclusion"
                    if folder.name in ("full-paths-c1", "controls-c1", "full-paths-c2") else
                    "Consult COORDINATION.md and campaign timestamps; cooperative locking is not physical host isolation"),
                completed_rows=len(rows), expected_rows=len(plan), unique_configurations=len(plan) // p["repeats"],
                repeats=p["repeats"], source_git_head=manifest["git_head"],
                source_files_verified=len(manifest["source_sha256"]),
                immutable_git_source_files_verified=len(manifest["source_sha256"]) - len(source_not_in_campaign_commit),
                sha_bound_source_files_not_in_campaign_commit=source_not_in_campaign_commit,
                later_committed_sources=later_committed_sources,
                manifest_sha256=sha(manifest_bytes), binary_sha256=manifest["binary_sha256"],
                runs_sha256=sha(raw), summary_rows_recomputed=summary_rows,
                current_source_files_changed_since_campaign=current_changed,
                current_binary_matches_campaign=sha(binary.read_bytes()) == manifest["binary_sha256"] if binary.exists() else None,
                trace_checksum_replay=trace_checks and not external, semantic_trace_groups=len(trace_agreement),
                stdout_reserialization_hash_matches=stdout_reproduced if not full else None,
                counters=dict(totals))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("campaign", nargs="*", help="result directory names or paths; defaults to complete-path C1/C2, controls C1, and final external C3")
    parser.add_argument("--allow-incomplete", action="store_true")
    parser.add_argument("--trace-checks", action="store_true")
    args = parser.parse_args()
    outputs = []
    failed = False
    for name in args.campaign or ("full-paths-c1", "controls-c1", "full-paths-c2", "external-c3"):
        path = Path(name)
        if not path.is_dir():
            path = RESULTS / name
        try:
            outputs.append(audit(path, args.allow_incomplete, args.trace_checks))
        except (ValueError, KeyError, FileNotFoundError, json.JSONDecodeError, subprocess.CalledProcessError) as error:
            outputs.append(dict(campaign=path.name, status="FAIL", error=str(error)))
            failed = True
    print(json.dumps(outputs, indent=2, ensure_ascii=False))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
