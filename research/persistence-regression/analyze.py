#!/usr/bin/env python3
"""Independently validate and summarize the frozen persistence-regression runs.

No build, benchmark, recovery, source mutation, or network request is performed.
Normal acceptance, fixed-hash ablation, intrusive diagnosis and lifecycle costs
remain separate. All planned observations, including adverse ones, are retained.
"""
from __future__ import annotations

import argparse
from collections import Counter, defaultdict
import csv
import gzip
import hashlib
import json
import math
from pathlib import Path
import re
import statistics
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[2]
SOURCE = "835a35653b9030727714eb058f1da8a579257e26"
BASELINE = "306d40af3cbf2fa591ddc7735064078ce2000903"
PRIOR = "fea801e0e62a8936300f9520768d37836c7986ab"
NAZO = ("baseline", "lazy", "writev", "prior", "candidate")
EXTERNAL = ("kevy", "redis", "valkey")
SCENARIOS = (("write", 1, 64), ("write", 4, 64), ("write", 4, 4096),
             ("tx2", 4, 64), ("mixed50", 4, 64))
FOCUSED = (("write", 1, 64), ("write", 4, 4096))
PLAN = {
    "main": (3, 100000, 256, ("baseline", "prior", "candidate", *EXTERNAL), SCENARIOS),
    "ablation": (4, 100000, 256, NAZO, FOCUSED),
    "diagnostic": (1, 12000, 256, NAZO, FOCUSED),
    "lifecycle": (2, 16384, 8192, ("baseline", "prior", "candidate"),
                  (("write", 4, 64), ("write", 4, 4096))),
    "smoke": (1, 128, 256, (*NAZO, "kevy"), SCENARIOS),
}
JOINT_FIELDS = [
    "service_ns", "precommit_ns", "serialize_ns", "queue_lock_ns",
    "frame_prepare_write_ns", "sync_ns", "leader_finish_ns", "committer_total_ns",
    "leader_count", "leader_batch_frames", "condvar_wait_ns",
    "durable_change_or_tx_total_ns", "condvar_wait_count",
]
METRICS = ("operations_per_second", "client_cpu_us_per_operation",
           "total_tick_cpu_us_per_operation", "p95_us", "p99_us", "p999_us",
           "rss_after_mib", "pss_after_mib")
KEY_FIELDS = ("rep", "engine", "workload", "workers", "payload")
HEX256 = re.compile(r"^[0-9a-f]{64}$")


def sha(data):
    return hashlib.sha256(data).hexdigest()


def numeric(value):
    return type(value) in (int, float) and math.isfinite(value)


def close(a, b):
    return numeric(a) and numeric(b) and math.isclose(a, b, rel_tol=1e-10, abs_tol=1e-8)


def scaled(value, divisor):
    return value / divisor if numeric(value) else None


def stats(values):
    values = [v for v in values if numeric(v)]
    return {"n": len(values), "median": statistics.median(values) if values else None,
            "min": min(values) if values else None, "max": max(values) if values else None}


def raw_quantile(values, quantile):
    ordered = sorted(values)
    return ordered[max(0, math.ceil(len(ordered) * quantile) - 1)] if ordered else None


def sample_stats(values):
    return {"count": len(values), "sum": sum(values),
            "mean": statistics.fmean(values) if values else None,
            "p50": raw_quantile(values, .5), "p95": raw_quantile(values, .95),
            "p99": raw_quantile(values, .99), "max": max(values) if values else None}


def case_key(case):
    return tuple(case.get(field) for field in KEY_FIELDS)


def option(argv, name):
    try:
        return argv[argv.index(name) + 1]
    except (ValueError, IndexError, TypeError):
        return None


class Audit:
    def __init__(self):
        self.checks = 0
        self.errors = []
        self.warnings = []
        self.input_files = {}

    def check(self, condition, location, message, observed=None):
        self.checks += 1
        if not condition:
            self.errors.append({"location": location, "message": message, "observed": observed})
        return bool(condition)

    def warn(self, location, message):
        self.warnings.append({"location": location, "message": message})

    def bytes(self, path):
        try:
            data = path.read_bytes()
            self.input_files[str(path)] = sha(data)
            return data
        except OSError as error:
            self.check(False, str(path), "cannot read input", str(error))
            return None

    def json(self, path):
        data = self.bytes(path)
        if data is None:
            return {}
        try:
            value = json.loads(data)
            if not isinstance(value, dict):
                raise ValueError("expected JSON object")
            return value
        except (ValueError, UnicodeError) as error:
            self.check(False, str(path), "invalid JSON object", str(error))
            return {}


class Sources:
    """Read fixed Git objects, never use changing working-tree source bytes."""
    def __init__(self, repository, audit):
        self.repository = repository
        self.audit = audit
        self.cache = {}

    def read(self, revision, path):
        key = (revision, path)
        if key not in self.cache:
            command = subprocess.run(["git", "show", f"{revision}:{path}"],
                                     cwd=self.repository, capture_output=True)
            self.audit.check(command.returncode == 0, f"git:{revision}:{path}",
                             "fixed source object unavailable", command.stderr.decode(errors="replace"))
            self.cache[key] = command.stdout if command.returncode == 0 else None
        return self.cache[key]


def hdr_upper(value):
    return value | ((1 << max(0, value.bit_length() - 11)) - 1)


def hdr_quantile(buckets, count, q):
    rank = max(1, math.ceil(count * q))
    seen = 0
    for upper, frequency in buckets:
        seen += frequency
        if seen >= rank:
            return upper
    return None


def histogram(phase, count, at, audit):
    buckets = phase.get("latency_histogram_upper_ns_count")
    valid = isinstance(buckets, list) and bool(buckets) and all(
        isinstance(row, list) and len(row) == 2 and
        type(row[0]) is int and row[0] > 0 and type(row[1]) is int and row[1] > 0
        for row in buckets)
    if not audit.check(valid, at, "HDR must contain positive integer [upper_ns,count] pairs"):
        return None
    latency = phase.get("latency_ns", {})
    audit.check(all(a[0] < b[0] for a, b in zip(buckets, buckets[1:])), at,
                "HDR endpoints must increase strictly")
    audit.check(sum(row[1] for row in buckets) == count == latency.get("samples"), at,
                "HDR, completed and sample counts differ")
    audit.check(all(hdr_upper(upper) == upper for upper, _ in buckets), at,
                "HDR endpoint is not a three-digit highest equivalent value")
    audit.check(latency.get("significant_digits") == 3, at, "HDR precision differs")
    for label, q in (("p50", .5), ("p95", .95), ("p99", .99), ("p999", .999)):
        calculated = hdr_quantile(buckets, count, q)
        audit.check(latency.get(label) == calculated, at, f"{label} reconstruction differs",
                    {"reported": latency.get(label), "calculated": calculated})
    audit.check(latency.get("max") == buckets[-1][0], at, "HDR maximum differs")
    audit.check(latency.get("p999_admitted") == (count >= 100000), at, "P99.9 sample gate differs")
    audit.check(close(latency.get("p999_upper_tail_samples"), count * .001), at,
                "P99.9 upper-tail expected sample count differs")
    return buckets


def snapshot_total(snapshot, field):
    client = snapshot.get("client", {}).get(field)
    server = snapshot.get("server")
    if server is None:
        return client
    value = server.get(field)
    return client + value if numeric(client) and numeric(value) else None


def resources(record, engine, at, audit, reopening=False, split=False):
    before, after = record.get("resources_before", {}), record.get("resources_after", {})
    bclient, aclient = before.get("client", {}).get("cpu_seconds"), after.get("client", {}).get("cpu_seconds")
    client = aclient - bclient if numeric(aclient) and numeric(bclient) else None
    bs, ass = before.get("server"), after.get("server")
    server = None
    if ass is not None:
        a, b = ass.get("cpu_seconds"), (bs or {}).get("cpu_seconds", 0)
        server = a - b if numeric(a) and numeric(b) else None
    total = client + server if numeric(client) and numeric(server) else client if ass is None else None
    audit.check(numeric(total) and total >= 0 and close(record.get("cpu_seconds_total"), total), at,
                "total process tick CPU does not match snapshots", total)
    audit.check((ass is not None and ((bs is None) == reopening)) if engine in ("redis", "valkey")
                else bs is None and ass is None, at, "client/server accounting scope differs")
    if split:
        audit.check(close(record.get("client_cpu_seconds"), client), at, "client tick CPU mismatch")
        audit.check(record.get("server_cpu_seconds") is None if server is None else
                    close(record.get("server_cpu_seconds"), server), at, "server tick CPU mismatch")
    for side, snapshot in (("before", before), ("after", after)):
        for kind in ("rss", "pss"):
            value = snapshot_total(snapshot, kind + "_kib")
            audit.check(numeric(value) and value >= 0 and record.get(f"total_{kind}_kib_{side}") == value,
                        at, f"{side} {kind} endpoint total differs")
    for who in ("client", "server"):
        a = (after.get(who) or {}).get("lifetime_rss_peak_kib")
        b = (before.get(who) or {}).get("lifetime_rss_peak_kib")
        if numeric(a) and numeric(b) and a < b:
            audit.warn(at, f"reported {who} VmHWM decreased; retained, not interpreted as a peak")


def provenance(meta, complete, at, audit, sources, expected_source, allow_local):
    revision = meta.get("source_revision", {})
    source = revision.get("stdout", "").strip()
    audit.check(revision.get("status") == 0 and source == expected_source, at,
                "measured source revision differs", source)
    status = meta.get("source_status", {})
    audit.check(status.get("status") == 0, at, "source status command failed")
    dirty = status.get("stdout", "")
    if dirty and allow_local:
        audit.warn(at, f"local source status retained: {dirty.strip()}")
    else:
        audit.check(not dirty, at, "formal measured source was not clean", dirty)
    elf = meta.get("elf_sha256")
    audit.check(isinstance(elf, str) and bool(HEX256.fullmatch(elf)), at, "invalid ELF SHA256 receipt")
    audit.check(complete.get("elf_sha256") == elf, at, "completion ELF differs from manifest")
    variants = meta.get("variants", {})
    audit.check(variants.get("baseline_commit") == BASELINE and variants.get("prior_commit") == PRIOR,
                at, "historical inputs differ")
    audit.check(set(variants.get("variants", {})) == set(NAZO), at, "variant source set differs")
    inputs = meta.get("inputs_sha256", {})
    audit.check(bool(inputs) and all(isinstance(v, str) and HEX256.fullmatch(v) for v in inputs.values()),
                at, "input source SHA256 records invalid")
    if source != expected_source:
        return
    for variant, files in variants.get("variants", {}).items():
        for path, record in files.items():
            generated = record.get("generated_sha256", "")
            audit.check(bool(HEX256.fullmatch(generated)), at, "invalid generated hash", f"{variant}/{path}")
            if path.endswith(".rs"):
                full = f"research/persistence-regression/bench/generated/{variant}/{path}"
                audit.check(inputs.get(full) == generated, at, "compiled source receipt differs", full)
            if "input_sha256" in record:
                origin = source if record.get("origin") == "working-tree" else record.get("origin")
                fixed = sources.read(origin, path)
                audit.check(fixed is not None and sha(fixed) == record["input_sha256"], at,
                            "variant input differs from fixed Git source", f"{variant}/{path}")
    for path, digest in inputs.items():
        if "/generated/" not in path:
            fixed = sources.read(source, path)
            audit.check(fixed is not None and sha(fixed) == digest, at, "benchmark input differs from fixed Git source", path)
    for field, path, record in (
        ("generator_sha256", "generate_variants.py", variants),
        ("script_sha256", "instrument.py", variants.get("diagnostic_instrumentation", {})),
        ("diagnostic_source_sha256", "diagnostic.rs", variants.get("diagnostic_instrumentation", {})),
    ):
        fixed = sources.read(source, "research/persistence-regression/" + path)
        audit.check(fixed is not None and sha(fixed) == record.get(field), at,
                    "source-generation tool receipt differs", path)
    rustc = meta.get("environment", {}).get("rustc", {})
    audit.check(rustc.get("status") == 0 and "rustc 1.100.0 " in rustc.get("stdout", ""), at,
                "toolchain receipt is not Rust 1.100.0")
    audit.check(variants.get("diagnostic_instrumentation", {}).get("fields") == JOINT_FIELDS[1:], at,
                "diagnostic field schema differs")


def phase_check(phase, ops, workers, engine, workload, at, audit):
    audit.check(phase.get("completed") == ops and phase.get("errors") == 0, at,
                "completion/error gate failed")
    reads = ops // 2 if workload == "mixed50" else 0
    audit.check(phase.get("reads") == reads and phase.get("writes") == ops - reads, at,
                "read/write composition differs")
    audit.check(phase.get("logical_writes") == (ops - reads) * (2 if workload == "tx2" else 1), at,
                "logical key-write count differs")
    audit.check(phase.get("worker_completed") == [ops // workers] * workers, at,
                "per-worker completed count differs")
    seconds = phase.get("seconds")
    audit.check(numeric(seconds) and seconds > 0, at, "invalid measured seconds")
    if numeric(seconds) and seconds > 0:
        audit.check(close(phase.get("operations_per_second"), ops / seconds), at, "throughput arithmetic differs")
        audit.check(close(phase.get("mean_cpu_cores_total"), phase.get("cpu_seconds_total", -1) / seconds),
                    at, "mean CPU arithmetic differs")
    audit.check(close(phase.get("cpu_ns_per_operation"), phase.get("cpu_seconds_total", -1) * 1e9 / ops),
                at, "tick CPU/op arithmetic differs")
    clock = phase.get("client_process_clock_ns")
    audit.check(type(clock) is int and clock >= 0 and
                close(phase.get("client_process_clock_ns_per_operation"), clock / ops), at,
                "high precision client-only CPU/op arithmetic differs")
    finish, lag = phase.get("worker_finish_ns", []), phase.get("worker_start_lag_ns", [])
    if audit.check(len(finish) == len(lag) == workers and all(type(x) is int for x in finish + lag),
                   at, "worker timing vectors invalid"):
        audit.check(all(0 <= a <= b for a, b in zip(lag, finish)) and close(seconds, max(finish) / 1e9),
                    at, "worker start/finish interval differs")
    histogram(phase, ops, at, audit)
    resources(phase, engine, at, audit)


def validate_row(row, case, meta, plan, at, audit, topology):
    result = row.get("result", {})
    if not audit.check(row.get("exit_code") == 0 and bool(result), at,
                       "operation process failed or result missing", row.get("stderr")):
        return
    cfg = result.get("config", {})
    ops, keys, workers, engine = (case[name] for name in ("ops", "keys", "workers", "engine"))
    for name in ("engine", "workload", "workers", "payload", "keys", "shards", "checkpoint"):
        audit.check(cfg.get(name) == case[name], at, f"configuration {name} differs")
    audit.check(result.get("schema") == 2, at, "result schema differs")
    audit.check(cfg.get("operations_per_worker", -1) * workers == ops, at, "operation total differs")
    warmup = 128 if plan == "smoke" else 1000
    audit.check(cfg.get("warmup_per_worker", -1) * workers == warmup, at, "warmup total differs")
    argv = row.get("argv", [])
    audit.check(bool(argv) and argv[0] == meta.get("binary"), at, "executable path differs from frozen receipt")
    for name, value in (("engine", engine), ("workload", case["workload"]), ("workers", workers),
                        ("keys", keys), ("payload", case["payload"]), ("shards", case["shards"]),
                        ("ops", ops), ("warmup-ops", warmup)):
        audit.check(option(argv, "--" + name) == str(value), at, f"command-line {name} differs")
    audit.check(("--checkpoint" in argv) == case["checkpoint"], at, "checkpoint flag differs")
    audit.check(result.get("setup", {}).get("initial_namespace_synced") is True, at,
                "initial namespace sync not confirmed")
    audit.check(result.get("directory_removed_on_return") is True, at, "own data cleanup not confirmed")
    for label, key in (("verification", "keys"), ("recovery", "verified_keys")):
        section = result.get(label, {})
        audit.check(section.get(key) == keys and section.get("all_payload_bytes") is True
                    and section.get("cardinality_checked") is True, at, f"{label} exact oracle failed")
    if engine == "baseline":
        audit.check(result.get("version") == BASELINE, at, "baseline identity differs")
    if engine == "kevy":
        audit.check(result.get("version") == "kevy-embedded 7.0.0 / e756b61f68c90f889757914eed4ebe608e1ea0dd", at,
                    "Kevy identity differs")
    if engine in ("redis", "valkey"):
        version = result.get("version", "")
        wanted = "v=8.12.0" if engine == "redis" else "v=9.2.1"
        audit.check(wanted in version and option(argv, "--server") == cfg.get("server"), at,
                    "external release/path differs", version)
    fixed = plan in ("ablation", "diagnostic")
    expected_hash = "fixed DefaultHasher, benchmark-only Nazo source transform" if fixed else \
                    "production RandomState, independent mapping recorded per open"
    audit.check(result.get("hash_mode") == expected_hash, at, "hash-mode label differs")
    before, recovered = result.get("key_shards"), result.get("recovered_key_shards")
    if engine in NAZO:
        valid = all(isinstance(values, list) and len(values) == keys and
                    all(type(v) is int and 0 <= v < case["shards"] for v in values)
                    for values in (before, recovered))
        audit.check(valid, at, "recorded key-to-shard map invalid")
        if fixed and valid:
            audit.check(before == recovered, at, "fixed map changed during reopen")
            topology.setdefault((keys, case["shards"]), before)
            audit.check(before == topology[(keys, case["shards"])], at,
                        "fixed topology differs across Nazo variants, repeats or diagnostic plan")
    else:
        audit.check(before is None and recovered is None, at, "external map incorrectly labeled as Nazo topology")
    for label, count in (("warmup", warmup), ("measurement", ops)):
        phase = result.get(label, {})
        phase_check(phase, count, workers, engine, case["workload"], at + "/" + label, audit)
        audit.check(("diagnostic" in phase) == (plan == "diagnostic"), at,
                    "intrusive diagnostics leaked into normal panel or are missing")
    rec = result.get("recovery", {})
    resources(rec.get("open_resources", {}), engine, at + "/recovery", audit,
              reopening=engine in ("redis", "valkey"), split=True)
    audit.check(numeric(rec.get("open_seconds")) and rec["open_seconds"] > 0, at,
                "recovery duration invalid")
    disk = result.get("disk", {})
    audit.check(disk.get("growth_bytes") == max(0, disk.get("bytes_after", 0) - disk.get("bytes_before", 0)),
                at, "logical file growth arithmetic differs")
    cp = result.get("checkpoint")
    if plan == "lifecycle":
        cp = cp or {}
        audit.check(cp.get("verified_keys") == keys and numeric(cp.get("seconds")) and cp["seconds"] > 0,
                    at, "checkpoint oracle/duration failed")
        resources(cp.get("resources", {}), engine, at + "/checkpoint", audit, split=True)
        audit.check(cp.get("bytes_before") == disk.get("bytes_after") and cp.get("bytes_after", -1) >= 8,
                    at, "checkpoint file-size interval invalid")
    else:
        audit.check(cp is None, at, "unexpected checkpoint")


def flatten(row, plan, dataset, valid):
    case, result = row.get("case", {}), row.get("result", {})
    m, rec, cp = result.get("measurement", {}), result.get("recovery", {}), result.get("checkpoint") or {}
    latency = m.get("latency_ns", {})
    output = {"dataset": dataset, "plan": plan, "run_index": row.get("index"), **case,
              "exit_code": row.get("exit_code"), "validation_ok": valid, "stderr": row.get("stderr", ""),
              "hash_mode": result.get("hash_mode"), "unit": "transactions/s" if case.get("workload") == "tx2" else "operations/s",
              "completed": m.get("completed"), "errors": m.get("errors"), "seconds": m.get("seconds"),
              "operations_per_second": m.get("operations_per_second"),
              "client_cpu_us_per_operation": scaled(m.get("client_process_clock_ns_per_operation"), 1000),
              "total_tick_cpu_us_per_operation": scaled(m.get("cpu_ns_per_operation"), 1000),
              "p999_admitted": latency.get("p999_admitted"), "max_us": scaled(latency.get("max"), 1000),
              "verified_keys": result.get("verification", {}).get("keys"), "recovered_keys": rec.get("verified_keys"),
              "logical_file_growth_bytes": result.get("disk", {}).get("growth_bytes"),
              "checkpoint_seconds": cp.get("seconds"), "recovery_seconds": rec.get("open_seconds"),
              "checkpoint_bytes_before": cp.get("bytes_before"), "checkpoint_bytes_after": cp.get("bytes_after")}
    for q in ("p50", "p95", "p99", "p999"):
        output[q + "_us"] = scaled(latency.get(q), 1000)
    buckets = m.get("latency_histogram_upper_ns_count", [])
    for name, threshold in (("100ms", 100000000), ("1s", 1000000000)):
        definite = ambiguous = 0
        for upper, count in buckets:
            lower = upper - (1 << max(0, upper.bit_length() - 11)) + 1
            definite += count if lower > threshold else 0
            ambiguous += count if lower <= threshold < upper else 0
        output[f"above_{name}_definite_count"] = definite
        output[f"above_{name}_boundary_ambiguous_count"] = ambiguous
    mapping = result.get("key_shards")
    if isinstance(mapping, list) and case.get("workers", 0) > 0:
        n = len(mapping) // case["workers"]
        shard_workers = defaultdict(Counter)
        for i, shard in enumerate(mapping):
            shard_workers[shard][i // n] += 1
        output["occupied_key_shards"] = len(shard_workers)
        output["cross_worker_key_shards"] = sum(len(c) > 1 for c in shard_workers.values())
        output["pairwise_cross_worker_key_collisions"] = sum(
            (sum(counts.values()) ** 2 - sum(v * v for v in counts.values())) // 2
            for counts in shard_workers.values())
    else:
        output.update(occupied_key_shards=None, cross_worker_key_shards=None,
                      pairwise_cross_worker_key_collisions=None)
    for metric in ("rss", "pss"):
        for side in ("before", "after"):
            output[f"{metric}_{side}_mib"] = scaled(m.get(f"total_{metric}_kib_{side}"), 1024)
    for phase, interval in (("checkpoint", cp.get("resources", {})), ("recovery", rec.get("open_resources", {}))):
        output[phase + "_tick_cpu_seconds"] = interval.get("cpu_seconds_total")
        for metric in ("rss", "pss"):
            for side in ("before", "after"):
                output[f"{phase}_{metric}_{side}_mib"] = scaled(interval.get(f"total_{metric}_kib_{side}"), 1024)
    return output


def expected_cases(plan, ops=None):
    repeats, default_ops, keys, engines, scenarios = PLAN[plan]
    ops = default_ops if ops is None else ops
    return {(rep, engine, workload, workers, payload):
            {"rep": rep, "engine": engine, "workload": workload, "workers": workers,
             "payload": payload, "ops": ops, "keys": keys,
             "shards": 1 if engine == "kevy" and workload == "tx2" else 256,
             "checkpoint": plan == "lifecycle"}
            for rep in range(repeats) for engine in engines for workload, workers, payload in scenarios}


def read_dataset(directory, args, audit, sources, topology):
    at = directory.name
    meta, complete = audit.json(directory / "manifest.json"), audit.json(directory / "COMPLETE.json")
    plan = meta.get("plan")
    if not audit.check(plan in PLAN, at, "unknown experiment plan", plan):
        return [], [], None
    runs = meta.get("runs", [])
    override = None
    if args.allow_local:
        observed_ops = {r.get("ops") for r in runs}
        if len(observed_ops) == 1:
            override = next(iter(observed_ops))
        audit.check(type(override) is int and override > 0, at, "local operation count invalid")
    expected = expected_cases(plan, override)
    audit.check(len(runs) == len(expected) and Counter(map(case_key, runs)) == Counter(expected.keys()), at,
                "declared matrix does not contain every required condition/repeat exactly once")
    for item in runs:
        audit.check(item == expected.get(case_key(item)), at, "declared case differs from fixed plan", item)
    audit.check(complete.get("runs") == len(runs), at, "COMPLETE run count differs")
    provenance(meta, complete, at, audit, sources, args.expected_source, args.allow_local)
    data = audit.bytes(directory / "index.jsonl")
    try:
        index = [json.loads(line) for line in data.decode().splitlines()] if data is not None else []
    except (ValueError, UnicodeError) as error:
        audit.check(False, at, "invalid index JSONL", str(error))
        index = []
    audit.check(len(index) == len(runs), at, "indexed run count incomplete", len(index))
    audit.check([r.get("index") for r in index] == list(range(1, len(runs) + 1)), at,
                "index sequence has a gap or duplicate")
    files = {r.get("file") for r in index}
    audit.check(files == {p.name for p in directory.glob("run-*.json.gz")}, at,
                "unindexed or missing run gzip files")
    flat, joint = [], []
    previous_end = None
    for position, entry in enumerate(index, 1):
        label = f"{at}/run-{position:03}"
        errors_before = len(audit.errors)
        wanted = runs[position - 1] if position <= len(runs) else {}
        audit.check(entry.get("case") == wanted, label, "index case differs from declared order")
        name = entry.get("file")
        if not audit.check(name == f"run-{position:03}.json.gz", label, "unexpected run filename", name):
            continue
        compressed = audit.bytes(directory / name)
        if compressed is None:
            continue
        audit.check(sha(compressed) == entry.get("sha256"), label, "gzip SHA256 differs from index")
        try:
            row = json.loads(gzip.decompress(compressed))
        except (OSError, ValueError, EOFError) as error:
            audit.check(False, label, "gzip CRC/content or JSON invalid", str(error))
            continue
        audit.check(row.get("index") == position and row.get("case") == wanted, label,
                    "retained row identity differs from manifest/index")
        audit.check(row.get("exit_code") == entry.get("exit_code"), label, "exit code differs from index")
        start, end = row.get("started_unix"), row.get("finished_unix")
        audit.check(numeric(start) and numeric(end) and end >= start, label, "wall timestamp order invalid")
        if numeric(start) and numeric(end):
            if previous_end is not None:
                audit.check(start >= previous_end, label, "own plan process intervals overlap")
            previous_end = end
        if wanted:
            validate_row(row, wanted, meta, plan, label, audit, topology)
        if plan == "diagnostic" and row.get("result"):
            for phase in ("warmup", "measurement"):
                diagnostic = diagnose(row, phase, label, audit)
                if diagnostic is not None and phase == "measurement":
                    joint.append({"dataset": at, "index": position, "case": wanted, **diagnostic})
        flat.append(flatten(row, plan, at, len(audit.errors) == errors_before))
    return flat, joint, meta


def cohort(rows):
    services = [r[0] for r in rows]
    sums = sum(services)
    output = {"n": len(rows), "service_ns": sample_stats(services),
              "leader_calls": sum(r[8] for r in rows), "followers": sum(r[8] == 0 for r in rows),
              "stage_ns": {name: sample_stats([r[i] for r in rows])
                           for i, name in enumerate(JOINT_FIELDS) if i not in (0, 8, 9, 12)},
              "individual_stage_fraction_of_sum_service":
                  {name: sum(r[i] for r in rows) / sums if sums else None
                   for i, name in enumerate(JOINT_FIELDS) if i not in (0, 8, 9, 12)}}
    partition = {"precommit": [r[1] for r in rows], "serialize": [r[2] for r in rows],
                 "committer_total": [r[7] for r in rows],
                 "unattributed_service": [r[0] - r[1] - r[2] - r[7] for r in rows]}
    output["nonoverlapping_service_partition"] = {
        name: {**sample_stats(values), "fraction_of_sum_service": sum(values) / sums if sums else None}
        for name, values in partition.items()}
    output["largest_partition_counts"] = dict(Counter(
        max(partition, key=lambda name: partition[name][i]) for i in range(len(rows))))
    output["encoding_plus_frame_prepare_write_ns"] = sample_stats([r[2] + r[4] for r in rows])
    output["wait_calls"] = sum(r[12] for r in rows)
    return output


def diagnose(row, phase_name, at, audit):
    phase = row["result"].get(phase_name, {})
    diagnostic = phase.get("diagnostic", {})
    case = row["case"]
    workers = case["workers"]
    ops = phase.get("completed", 0)
    groups = diagnostic.get("worker_joint_samples")
    label = at + "/" + phase_name + "/diagnostic"
    valid = (diagnostic.get("fields") == JOINT_FIELDS and isinstance(groups, list)
             and len(groups) == workers and all(isinstance(g, list) and len(g) == ops // workers for g in groups)
             and all(isinstance(r, list) and len(r) == 13 and all(type(v) is int and v >= 0 for v in r)
                     for group in groups for r in group))
    if not audit.check(valid, label, "joint observation shape/schema/count invalid"):
        return None
    rows = [r for group in groups for r in group]
    audit.check(Counter(hdr_upper(r[0]) for r in rows) ==
                Counter(dict(phase["latency_histogram_upper_ns_count"])), label,
                "joint service observations do not exactly reconstruct HDR buckets")
    audit.check(all(r[0] > 0 and r[8] in (0, 1) and (r[9] > 0 if r[8] else r[9] == 0)
                    for r in rows), label, "leader/frame count invalid")
    audit.check(sum(r[9] for r in rows) == phase["writes"], label,
                "all leader batches do not cover the measured write frames exactly once")
    audit.check(all(r[3] <= r[7] and r[10] <= r[7] and r[7] <= r[11] <= r[0] for r in rows),
                label, "nested interval exceeds containing interval")
    audit.check(all(r[1] + r[2] + r[7] <= r[0] for r in rows), label,
                "disjoint precommit/serialization/commit intervals exceed service")
    audit.check(all(r[8] == 1 or (r[4] == r[5] == r[6] == 0) for r in rows), label,
                "follower reports local journal/sync/finish stages")
    audit.check(all((r[12] == 0) == (r[10] == 0) for r in rows), label,
                "wait count/time relationship invalid")
    if workers == 1:
        audit.check(all(r[8] == r[9] == 1 and r[10] == r[12] == 0 for r in rows), label,
                    "single-worker calls must all lead one-frame batches with no condition wait")
    leaders = [r for r in rows if r[8]]
    slow_count = max(1, math.ceil(len(rows) / 100))
    slow = sorted(rows, key=lambda r: r[0], reverse=True)[:slow_count]
    batch_distribution = dict(sorted(Counter(r[9] for r in leaders).items()))
    return {
        "observations": len(rows), "all": cohort(rows), "slowest_one_percent": cohort(slow),
        "cohort_method": "top ceil(N/100) complete calls ranked by raw service_ns; ties use retained worker/order; no phase-wise quantile addition",
        "slowest_one_percent_min_service_ns": min(r[0] for r in slow),
        "leaders": len(leaders), "leader_batch_frames_total": sum(r[9] for r in leaders),
        "leader_batch_frames_mean": statistics.fmean(r[9] for r in leaders) if leaders else None,
        "leader_batch_frame_count_distribution": batch_distribution,
        "leader_sync_wall_ns": sample_stats([r[5] for r in leaders]),
        "leader_write_wall_ns": sample_stats([r[4] for r in leaders]),
        "leader_finish_wall_ns": sample_stats([r[6] for r in leaders]),
        "sync_count_scope": "leader_count is an instrumented successful append-batch count, not an independent syscall trace; source has one sync_data per such batch",
        "scope": "intrusive mechanism observations only; not acceptance P99.9, scheduler attribution, physical I/O decomposition or causal fractions",
    }


def aggregate(rows):
    groups = defaultdict(list)
    for row in rows:
        if row["validation_ok"] and numeric(row["operations_per_second"]):
            groups[(row["plan"], row["workload"], row["workers"], row["payload"], row["engine"])].append(row)
    return groups


def ratios(rows):
    indexed = {(r["plan"], r["rep"], r["workload"], r["workers"], r["payload"], r["engine"]): r
               for r in rows if r["validation_ok"]}
    output = []
    for plan in ("main", "ablation", "lifecycle", "smoke"):
        pairs = [(engine, "baseline") for engine in ("lazy", "writev", "prior", "candidate")]
        pairs += [("candidate", "prior")]
        if plan == "main":
            pairs += [("candidate", other) for other in EXTERNAL]
        for workload, workers, payload in PLAN[plan][4]:
            for candidate, base in pairs:
                for metric in METRICS:
                    values = []
                    for rep in range(PLAN[plan][0]):
                        a = indexed.get((plan, rep, workload, workers, payload, candidate), {})
                        b = indexed.get((plan, rep, workload, workers, payload, base), {})
                        av, bv = a.get(metric), b.get(metric)
                        if numeric(av) and numeric(bv) and bv > 0:
                            values.append({"rep": rep, "numerator": av, "denominator": bv, "ratio": av / bv})
                    if not values:
                        continue
                    adverse = sum(v["ratio"] < 1 if metric == "operations_per_second" else v["ratio"] > 1 for v in values)
                    output.append({"plan": plan, "workload": workload, "workers": workers, "payload": payload,
                                   "numerator_engine": candidate, "denominator_engine": base,
                                   "metric": metric, "ratios": values, "summary": stats(v["ratio"] for v in values),
                                   "adverse_repeats": adverse,
                                   "expected_repeats": PLAN[plan][0]})
    return output


def interactions(rows):
    indexed = {(r["rep"], r["workload"], r["workers"], r["payload"], r["engine"]): r
               for r in rows if r["plan"] == "ablation" and r["validation_ok"]}
    output = []
    for workload, workers, payload in FOCUSED:
        for metric in METRICS:
            observations = []
            for rep in range(4):
                values = {engine: indexed.get((rep, workload, workers, payload, engine), {}).get(metric)
                          for engine in ("baseline", "lazy", "writev", "prior")}
                if not all(numeric(v) and v > 0 for v in values.values()):
                    continue
                b, l, w, p = (values[k] for k in ("baseline", "lazy", "writev", "prior"))
                observations.append({"rep": rep, "multiplicative": p * b / (l * w),
                                     "additive_in_metric_units": p - l - w + b,
                                     "lazy_effect_without_writev": l / b,
                                     "lazy_effect_with_writev": p / w,
                                     "writev_effect_without_lazy": w / b,
                                     "writev_effect_with_lazy": p / l})
            if observations:
                output.append({"workload": workload, "workers": workers, "payload": payload,
                               "metric": metric, "observations": observations,
                               "multiplicative_summary": stats(v["multiplicative"] for v in observations)})
    return output


def fmt(value, precision=3):
    return f"{value:,.{precision}f}" if numeric(value) else "—"


def range_cell(values, precision=3):
    s = stats(values)
    return f"{fmt(s['median'], precision)} [{fmt(s['min'], precision)}, {fmt(s['max'], precision)}]"


def write_summary(path, validation, rows, diagnostics, comparisons, interaction):
    groups = aggregate(rows)
    lines = ["# Persistence regression: independent results and validation", "",
             f"Source: `{validation['expected_source']}`.", "",
             f"**Validation: {validation['status']}; {validation['checks']} checks, "
             f"{len(validation['errors'])} errors, {len(validation['warnings'])} warnings.**", "",
             f"Retained rows: {len(rows)}. Dataset count: {len(validation['datasets'])}. "
             "All attempts and adverse observations remain in metrics.csv; no slow sample is excluded.", "",
             "Normal performance, fixed-hash ablation, intrusive diagnosis and lifecycle observations "
             "are separate experiments, potentially on different guests. Never pool their samples.", "",
             "The executable itself is absent from these evidence packages. ELF validation compares "
             "manifest/completion identity records, not independently rehashed executable bytes. "
             "Fixed Git input hashes and generated-source receipts are independently cross-checked.", "",
             "## Complete observations", "",
             "Each cell is median [minimum, maximum] across the retained repetitions. Rate is calls/s "
             "(tx2: transactions/s). Latency and CPU are μs/call; RSS/PSS are endpoint MiB, not peaks. "
             "Client CPU uses CLOCK_PROCESS_CPUTIME_ID: it includes embedded-engine threads but only "
             "the client for Redis/Valkey. Total tick CPU includes their owned server. Do not compare "
             "RESP client CPU alone with total embedded-engine CPU as a product efficiency result.", ""]
    for plan in ("main", "ablation", "smoke"):
        selected = [(key, group) for key, group in groups.items() if key[0] == plan]
        if not selected:
            continue
        lines += [f"### {plan}", "",
                  "| Workload/workers/bytes | Engine | N | Rate | Client CPU | Total tick CPU | P95 | P99 | P99.9 | RSS / PSS |",
                  "|---|---|---:|---:|---:|---:|---:|---:|---:|---|"]
        for (_, workload, workers, payload, engine), group in sorted(selected):
            cells = [range_cell([r[m] for r in group]) for m in METRICS[:6]]
            memory = range_cell([r["rss_after_mib"] for r in group]) + " / " + range_cell([r["pss_after_mib"] for r in group])
            lines.append(f"| {workload}/{workers}/{payload} | {engine} | {len(group)} | " + " | ".join(cells) + f" | {memory} |")
        lines.append("")
        if plan == "smoke":
            lines += ["Smoke observations are correctness checks; their P99.9 is not admitted for performance acceptance.", ""]
    lines += ["## Direct within-repeat ratios", "",
              "Each ratio divides the two observations from the same declared repetition before summarizing. "
              "Higher rate is better; lower CPU, latency and memory are better. Adverse counts retain ties "
              "as ties and use no arbitrary tolerance. These are descriptive samples, not significance or an SLO proof.", "",
              "| Plan | Workload/workers/bytes | Ratio | Metric | Median [min,max] | Adverse / observed |",
              "|---|---|---|---|---:|---:|"]
    for r in comparisons:
        lines.append(f"| {r['plan']} | {r['workload']}/{r['workers']}/{r['payload']} | "
                     f"{r['numerator_engine']}/{r['denominator_engine']} | {r['metric']} | "
                     f"{range_cell([v['ratio'] for v in r['ratios']], 6)} | {r['adverse_repeats']}/{len(r['ratios'])} |")
    lines += ["", "## Rare long calls outside a percentile-only view", "",
              "Every run's maximum HDR bucket and strict >100 ms / >1 s counts are in metrics.csv. "
              "A histogram bucket intersecting a threshold is separately labeled ambiguous; no exact "
              "raw maximum is invented. The following table lists any normal-panel run with a bucket "
              "reaching 100 ms; an empty table means no such observation, not a bound on future tails.", "",
              "| Plan/run | Workload/workers/bytes | Engine | Max bucket upper ms | Definitely >100 ms | Definitely >1 s | Threshold-ambiguous calls |",
              "|---|---|---|---:|---:|---:|---:|"]
    for r in rows:
        if r["plan"] == "diagnostic" or not numeric(r.get("max_us")) or r["max_us"] < 100000:
            continue
        lines.append(f"| {r['plan']}/{r['run_index']} | {r['workload']}/{r['workers']}/{r['payload']} | "
                     f"{r['engine']} | {fmt(r['max_us']/1000)} | {r['above_100ms_definite_count']} | "
                     f"{r['above_1s_definite_count']} | "
                     f"{r['above_100ms_boundary_ambiguous_count'] + r['above_1s_boundary_ambiguous_count']} |")
    lines += ["", "## Lazy clock × four-frame writev interaction", "",
              "Factorial identities: baseline B, lazy-only L, writev-only W, old combined prior P. "
              "W means the inherited four-frame writev implementation, not a single-frame-only test. "
              "The dimensionless multiplicative interaction is P×B/(L×W); 1 means multiplicative "
              "separability for that metric. No causal mechanism follows from its sign alone. "
              "Per-repeat arithmetic, additive interactions and conditional effects are in validation.json.", "",
              "| Workload/workers/bytes | Metric | Multiplicative interaction: median [min,max] |",
              "|---|---|---:|"]
    for r in interaction:
        lines.append(f"| {r['workload']}/{r['workers']}/{r['payload']} | {r['metric']} | "
                     f"{range_cell([v['multiplicative'] for v in r['observations']], 6)} |")
    lines += ["", "## Joint stage diagnosis", "",
              "The diagnostic executable instruments each complete call, uses a different ELF and perturbs "
              "CPU/scheduling/group formation. It does not establish acceptance P99.9. The slow cohort is "
              "the largest ceil(N/100) raw service observations, with all their own joint stage values retained.", "",
              "Precommit, serialize and committer_total are disjoint intervals within service; the residual "
              "contains uninstrumented entry/return/staging/publication work and instrumentation gaps. "
              "Queue lock, frame/write, sync, finish and condition wait are components inside committer_total; "
              "do not add them to that total. Wait includes condition-variable lock reacquisition. "
              "A follower's own sync_ns is zero: its wait cannot be equated to device service time.", "",
              "Precommit includes hashing, shard acquisition and callback execution; it is not pure lock wait. "
              "TTL clock translation and Operation construction occur after precommit ends and before serialization "
              "starts, so they remain in the residual. Every stage measures wall time, including preemption. "
              "One leader prepares/writes frames for other callers as well as its own; a single leader row is "
              "not an equal one-transaction CPU unit across implementations.", "",
              "Candidate serialization includes CRC, historical serialization does not. Compare encode+frame/write "
              "when discussing work moved across this boundary. Leader_count is source-instrumented batch leadership, "
              "not an independently observed syscall count. Candidate CRC is still a separate scan after encoding; "
              "the shared span does not mean the scan was fused with serialization.", "",
              "| Workload/workers/bytes | Engine | N | Leaders | Frames/leader | Sync mean μs | Slow 1% service mean μs | Slow precommit / encode / commit / residual |",
              "|---|---|---:|---:|---:|---:|---:|---|"]
    for r in diagnostics:
        c, slow = r["case"], r["slowest_one_percent"]
        partition = slow["nonoverlapping_service_partition"]
        fractions = " / ".join(fmt(partition[k]["fraction_of_sum_service"] * 100, 2) + "%"
                               for k in ("precommit", "serialize", "committer_total", "unattributed_service"))
        lines.append(f"| {c['workload']}/{c['workers']}/{c['payload']} | {c['engine']} | {r['observations']} | "
                     f"{r['leaders']} | {fmt(r['leader_batch_frames_mean'])} | {fmt(r['leader_sync_wall_ns']['mean']/1000)} | "
                     f"{fmt(slow['service_ns']['mean']/1000)} | {fractions} |")
    lines += ["", "## Lifecycle", "",
              "Checkpoint follows quiescent workload completion. Recovery is warm-cache reopening, not a cold "
              "device or power-loss test. Tick CPU can quantize short phases to zero. Memory is immediate "
              "before/after RSS/PSS, not transient peaks.", "",
              "| Workload/workers/bytes | Engine | N | Checkpoint ms | CP tick CPU ms | CP bytes before → after | Recovery ms | Recovery tick CPU ms | CP after RSS / PSS MiB | Recovery after RSS / PSS MiB |",
              "|---|---|---:|---:|---:|---|---:|---:|---|---|"]
    for key, group in sorted(groups.items()):
        plan, workload, workers, payload, engine = key
        if plan != "lifecycle":
            continue
        cells = [range_cell([scaled(r[metric], .001) for r in group]) for metric in
                 ("checkpoint_seconds", "checkpoint_tick_cpu_seconds")]
        disk = range_cell([r["checkpoint_bytes_before"] for r in group], 0) + " → " + range_cell([r["checkpoint_bytes_after"] for r in group], 0)
        cells += [disk] + [range_cell([scaled(r[metric], .001) for r in group]) for metric in
                          ("recovery_seconds", "recovery_tick_cpu_seconds")]
        for phase in ("checkpoint", "recovery"):
            cells.append(range_cell([r[phase+"_rss_after_mib"] for r in group]) + " / " + range_cell([r[phase+"_pss_after_mib"] for r in group]))
        lines.append(f"| {workload}/{workers}/{payload} | {engine} | {len(group)} | " + " | ".join(cells) + " |")
    lines += ["", "## Scope and unresolved attribution", "",
              "- Full-contract equivalent comparison is Nazo baseline/prior/candidate. Kevy/Redis/Valkey are "
              "the inherited successful synchronous-ack controls with explicitly different failure/integrity/transport contracts.",
              "- Fixed hashing controls Nazo shard topology in the ablation and diagnostic plans. Default main/lifecycle "
              "instances retain independently randomized production maps. Their maps are recorded, not silently equated.",
              "- User-space wall timestamps cannot separate device work, kernel execution, runnable delay, host steal "
              "or blocked waiting. Stage correlation locates observed time; it is not a unique physical root cause.",
              "- Throughput uses fixed-count closed-loop workers. The panel is not an open-arrival overload/SLO experiment.",
              "- These filesystem/guest measurements and existing fault tests are not physical power-cut evidence.",
              "- Invalid observations remain in metrics.csv and validation.json. Any validation error prevents a complete acceptance claim.", ""]
    if validation["errors"]:
        lines += ["## Validation errors", ""]
        for error in validation["errors"][:30]:
            lines.append(f"- {error['location']}: {error['message']}; observed {error['observed']!r}")
        lines.append("")
    path.write_text("\n".join(lines) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--source-repo", type=Path, default=ROOT)
    parser.add_argument("--expected-source", default=SOURCE)
    parser.add_argument("--allow-local", action="store_true",
                        help="explicitly allow smoke/overridden-count local checks; never formal acceptance")
    args = parser.parse_args()
    audit = Audit()
    sources = Sources(args.source_repo, audit)
    candidates = [args.evidence / "manifest.json"] if (args.evidence / "manifest.json").is_file() else sorted(args.evidence.rglob("manifest.json"))
    directories = [p.parent for p in candidates if p.parent.name.startswith("regression-") or
                   args.allow_local and p.parent.name.startswith("local-") or p.parent == args.evidence]
    audit.check(bool(directories), str(args.evidence), "no selected evidence datasets")
    args.output.mkdir(parents=True, exist_ok=True)
    rows, diagnostics, metadata = [], [], []
    topology = {}
    for directory in directories:
        flat, joint, meta = read_dataset(directory, args, audit, sources, topology)
        rows.extend(flat)
        diagnostics.extend(joint)
        if meta:
            metadata.append((directory.name, meta))
    plans = Counter(meta["plan"] for _, meta in metadata)
    if not args.allow_local:
        audit.check(plans == Counter({"main": 1, "ablation": 1, "diagnostic": 1, "lifecycle": 1}),
                    "complete package", "all four formal plans required exactly once", dict(plans))
    audit.check(all(count == 1 for count in plans.values()), "complete package", "duplicate plan datasets would mix campaigns")
    by_plan = {meta["plan"]: meta for _, meta in metadata}
    if "main" in by_plan and "lifecycle" in by_plan:
        audit.check(by_plan["main"]["elf_sha256"] == by_plan["lifecycle"]["elf_sha256"], "identity", "main/lifecycle ELF differs")
    if "ablation" in by_plan and "diagnostic" in by_plan:
        audit.check(by_plan["ablation"]["elf_sha256"] != by_plan["diagnostic"]["elf_sha256"], "identity", "diagnostic did not use a separate executable")
    if metadata:
        reference = metadata[0][1]
        for name, meta in metadata[1:]:
            audit.check(meta["inputs_sha256"] == reference["inputs_sha256"], name, "source input receipts differ across plans")
            audit.check(meta["variants"] == reference["variants"], name, "generated variant receipts differ across plans")
    comparisons, interaction = ratios(rows), interactions(rows)
    validation = {"schema": 1, "expected_source": args.expected_source,
                  "status": "failed" if audit.errors else "local_checks_passed" if args.allow_local else "passed",
                  "formal_acceptance": not audit.errors and not args.allow_local,
                  "checks": audit.checks, "errors": audit.errors, "warnings": audit.warnings,
                  "datasets": [{"directory": name, "plan": m["plan"], "runs": len(m["runs"]),
                                "elf_sha256_recorded": m["elf_sha256"], "source_revision": m["source_revision"]}
                               for name, m in metadata],
                  "retained_rows": len(rows), "valid_rows": sum(r["validation_ok"] for r in rows),
                  "input_files_sha256": audit.input_files, "comparisons": comparisons,
                  "ablation_interactions": interaction,
                  "provenance_scope": "fixed Git input bytes and source receipts checked; ELF identity records checked, ELF bytes not supplied",
                  "resource_boundary": "client high-precision CPU is not server+client CPU for RESP; total tick CPU includes owned server",
                  "topology_scope": "all selected fixed-hash Nazo maps matched across variants/repeats and reopen"}
    (args.output / "validation.json").write_text(json.dumps(validation, indent=2) + "\n")
    fieldnames = list(dict.fromkeys(k for row in rows for k in row))
    with (args.output / "metrics.csv").open("w", newline="") as handle:
        writer = csv.DictWriter(handle, fieldnames=fieldnames)
        writer.writeheader()
        writer.writerows(rows)
    diagnostic_report = {"schema": 1, "fields": JOINT_FIELDS, "runs": diagnostics,
                         "scope": "separate intrusive mechanism evidence; no acceptance tail or CPU conclusions",
                         "crc_boundary": "candidate CRC moves into serialize_ns; historical CRC is in frame_prepare_write_ns",
                         "overlap": "committer/condvar/durable totals overlap; only named service partition is additive",
                         "precommit_boundary": "hashing, shard acquisition and callback; clock translation and Operation construction remain in the residual",
                         "batch_attribution": "leader journal spans include work for other callers; individual rows are not equal one-transaction CPU units",
                         "wall_time_boundary": "stage wall time includes preemption; sync span is not measured device latency or syscall-only service"}
    (args.output / "diagnostic-summary.json").write_text(json.dumps(diagnostic_report, indent=2) + "\n")
    write_summary(args.output / "summary.md", validation, rows, diagnostics, comparisons, interaction)
    print(json.dumps({"status": validation["status"], "checks": audit.checks,
                      "errors": len(audit.errors), "warnings": len(audit.warnings),
                      "rows": len(rows), "output": str(args.output)}))
    return 1 if audit.errors else 0


if __name__ == "__main__":
    sys.exit(main())
