#!/usr/bin/env python3
"""Independently validate one durable CI artifact; never run benchmarks.

HDR 7.6.0 Histogram::value_at_quantile uses ceil(q*N), at least rank one,
and returns the highest equivalent value of the selected bucket.
"""
from __future__ import annotations
import argparse
from collections import Counter, defaultdict
import csv
import hashlib
import json
import math
from pathlib import Path
import re
import statistics
import subprocess
import sys

BASELINE = "306d40af3cbf2fa591ddc7735064078ce2000903"
ENGINES = ("baseline", "candidate", "kevy", "redis", "valkey")
SCENARIOS = (("write", 1, 64), ("write", 4, 64), ("write", 4, 4096), ("tx2", 4, 64), ("mixed50", 4, 64))
METRICS = ("operations_per_second", "cpu_us_per_operation", "p95_us", "p99_us", "p999_us", "rss_after_mib", "pss_after_mib")
LIFE = tuple(f"{p}_{m}" for p in ("checkpoint", "recovery") for m in
             ("seconds", "cpu_seconds", "rss_before_mib", "rss_after_mib", "pss_before_mib", "pss_after_mib"))
FIELDS = ("rep", "engine", "workload", "workers", "payload")

def sha(path): return hashlib.sha256(path.read_bytes()).hexdigest()
def number(x): return type(x) in (int, float) and math.isfinite(x)
def equal(a, b): return number(a) and number(b) and math.isclose(a, b, rel_tol=1e-10, abs_tol=1e-9)
def scaled(x, denominator): return x / denominator if number(x) else None
def key(case): return tuple(case.get(field) for field in FIELDS)
def stat(values):
    values = [v for v in values if number(v)]
    return dict(n=len(values), median=statistics.median(values) if values else None,
                min=min(values) if values else None, max=max(values) if values else None)

class Audit:
    def __init__(self): self.errors, self.warnings, self.checks = [], [], 0
    def check(self, condition, at, text, observed=None):
        self.checks += 1
        if not condition: self.errors.append(dict(location=at, message=text, observed=observed))
        return bool(condition)
    def warn(self, at, text): self.warnings.append(dict(location=at, message=text))
    def read(self, path):
        try: return json.loads(path.read_text())
        except (OSError, ValueError) as e:
            self.check(False, str(path), "Cannot read JSON", str(e)); return {}

def quantile(buckets, count, q):
    rank, cumulative = max(1, math.ceil(min(q, 1.0) * count)), 0
    for upper, frequency in buckets:
        cumulative += frequency
        if cumulative >= rank: return upper
    return 0

def histogram(m, count, at, audit):
    buckets, latency = m.get("latency_histogram_upper_ns_count"), m.get("latency_ns", {})
    valid = isinstance(buckets, list) and all(isinstance(r, list) and len(r) == 2 and
                type(r[0]) is int and r[0] > 0 and type(r[1]) is int and r[1] > 0 for r in buckets)
    if not audit.check(valid, at, "HDR requires positive [upper_ns,count] integer pairs"): return
    audit.check(all(a[0] < b[0] for a, b in zip(buckets, buckets[1:])), at, "HDR endpoints not strictly increasing")
    audit.check(sum(v[1] for v in buckets) == count == latency.get("samples"), at, "HDR frequency/sample/completed count mismatch")
    audit.check(latency.get("significant_digits") == 3, at, "HDR significant digits differ")
    # Lowest discernible value 1, 3 significant digits, 2048 sub-buckets.
    audit.check(all(u == (u | ((1 << max(0, u.bit_length() - 11)) - 1)) for u, _ in buckets), at, "Invalid HDR highest-equivalent endpoint")
    for label, q in (("p50", .5), ("p95", .95), ("p99", .99), ("p999", .999)):
        calculated = quantile(buckets, count, q)
        audit.check(latency.get(label) == calculated, at, f"{label} differs from ceil(q*N) reconstruction",
                    dict(reported=latency.get(label), calculated=calculated))
    audit.check(latency.get("max") == (buckets[-1][0] if buckets else 0), at, "HDR maximum mismatch")
    audit.check(latency.get("p999_admitted") == (count >= 100000), at, "P99.9 admission mismatch")
    audit.check(equal(latency.get("p999_upper_tail_samples"), count * .001), at, "P99.9 upper-tail count mismatch")

def total(snapshot, metric):
    c, s = snapshot.get("client", {}).get(metric), snapshot.get("server")
    if s is None: return c if number(c) else None
    v = s.get(metric)
    return c + v if number(c) and number(v) else None

def resource(record, at, audit, engine, new_server=False, split=False):
    before, after = record.get("resources_before", {}), record.get("resources_after", {})
    bc, ac = before.get("client", {}).get("cpu_seconds"), after.get("client", {}).get("cpu_seconds")
    c = ac - bc if number(ac) and number(bc) else None
    bs, ass = before.get("server"), after.get("server")
    s = None
    if ass is not None:
        b, a = (bs or {}).get("cpu_seconds", 0), ass.get("cpu_seconds")
        s = a - b if number(a) and number(b) else None
    t = c + s if number(c) and number(s) else c if ass is None else None
    audit.check(equal(record.get("cpu_seconds_total"), t) and t >= 0, at, "CPU does not match snapshots", t)
    if split:
        audit.check(equal(record.get("client_cpu_seconds"), c), at, "Parent CPU delta mismatch")
        audit.check(record.get("server_cpu_seconds") is None if s is None else equal(record.get("server_cpu_seconds"), s), at, "Server CPU delta/cumulative mismatch")
    if engine in ("redis", "valkey"):
        audit.check(ass is not None and ((bs is None) == new_server), at, "RESP process scope mismatch")
    else: audit.check(bs is None and ass is None, at, "Unexpected server in embedded scope")
    for metric in ("rss", "pss"):
        for side, snap in (("before", before), ("after", after)):
            v = total(snap, metric + "_kib")
            audit.check(v is not None and record.get(f"total_{metric}_kib_{side}") == v, at, f"{side} {metric} total mismatch")
    for proc in ("client", "server"):
        b, a = (before.get(proc) or {}).get("lifetime_rss_peak_kib"), (after.get(proc) or {}).get("lifetime_rss_peak_kib")
        if number(a) and number(b) and a < b: audit.warn(at, f"Reported {proc} VmHWM decreased; retained without reinterpretation")

def option(argv, name):
    try: return argv[argv.index(name) + 1]
    except (ValueError, IndexError, TypeError): return None

def validate_row(row, meta, receipt, plan, at, audit):
    result, case = row.get("result", {}), row.get("case", {})
    audit.check(row.get("exit_code") == 0, at, "Nonzero exit code", row.get("stderr"))
    if not audit.check(bool(result), at, "Result missing"): return
    cfg, m, rec = result.get("config", {}), result.get("measurement", {}), result.get("recovery", {})
    ops, keys = (100000, 256) if plan == "main" else (32768, 16384)
    workers, engine, workload = case.get("workers"), case.get("engine"), case.get("workload")
    audit.check(result.get("schema") == 1, at, "Unsupported schema")
    for f in ("engine", "workload", "workers", "payload", "shards", "checkpoint"):
        audit.check(cfg.get(f) == case.get(f), at, f"Configuration {f} differs from plan")
    audit.check(cfg.get("keys") == meta.get("keys") == keys, at, "Dataset key count mismatch")
    audit.check(case.get("ops") == ops == cfg.get("operations_per_worker", -1) * workers, at, "Requested operation total mismatch")
    audit.check(cfg.get("warmup_per_worker", -1) * workers == 1000, at, "Warmup count mismatch")
    audit.check(case.get("shards") == (1 if engine == "kevy" and workload == "tx2" else 256), at, "Shard method mismatch")
    audit.check(case.get("checkpoint") == (plan == "lifecycle"), at, "Checkpoint method mismatch")
    argv = row.get("argv", [])
    for name, value in (("--engine", engine), ("--workload", workload), ("--workers", workers), ("--keys", keys),
                        ("--payload", case.get("payload")), ("--shards", case.get("shards")), ("--ops", ops), ("--warmup-ops", 1000)):
        audit.check(option(argv, name) == str(value), at, f"Command line {name} mismatch")
    audit.check(bool(argv) and argv[0] == receipt.get("elf_path"), at, "Executable path differs from frozen receipt")
    audit.check(("--checkpoint" in argv) == (plan == "lifecycle"), at, "Checkpoint argv mismatch")
    if engine in ("redis", "valkey"):
        r = receipt.get(engine, {}).get("version", {})
        audit.check(option(argv, "--server") == (r.get("argv") or [None])[0], at, "Reference executable path differs")
        audit.check(result.get("version") == r.get("stdout", "").strip(), at, "Reference version differs from receipt")
    if engine == "baseline": audit.check(result.get("version") == BASELINE, at, "Baseline identity differs")
    if engine == "kevy": audit.check(result.get("version") == "kevy-embedded 7.0.0 / e756b61f68c90f889757914eed4ebe608e1ea0dd", at, "Kevy identity differs")
    audit.check(result.get("setup", {}).get("initial_namespace_synced") is True, at, "Initial namespace sync missing")
    audit.check(result.get("directory_removed_on_return") is True, at, "Cleanup not confirmed")
    for section, field in (("verification", "keys"), ("recovery", "verified_keys")):
        r = result.get(section, {})
        audit.check(r.get(field) == keys and r.get("all_payload_bytes") is True and r.get("cardinality_checked") is True,
                    at, f"{section} complete byte/cardinality oracle missing")
    audit.check(m.get("completed") == ops and m.get("errors") == 0, at, "Completion count/error gate failed")
    reads = ops // 2 if workload == "mixed50" else 0
    audit.check(m.get("reads") == reads and m.get("writes") == ops - reads, at, "Read/write composition differs")
    audit.check(m.get("logical_writes") == (ops - reads) * (2 if workload == "tx2" else 1), at, "Logical key-write count mismatch")
    audit.check(m.get("worker_completed") == [ops // workers] * workers, at, "Worker completion counts differ")
    elapsed = m.get("seconds")
    audit.check(number(elapsed) and elapsed > 0, at, "Measured duration invalid")
    if number(elapsed) and elapsed > 0:
        audit.check(equal(m.get("operations_per_second"), ops / elapsed), at, "Throughput arithmetic mismatch")
        audit.check(equal(m.get("mean_cpu_cores_total"), m.get("cpu_seconds_total", -1) / elapsed), at, "CPU cores arithmetic mismatch")
    audit.check(equal(m.get("cpu_ns_per_operation"), m.get("cpu_seconds_total", -1) * 1e9 / ops), at, "CPU/operation arithmetic mismatch")
    finish, lag = m.get("worker_finish_ns", []), m.get("worker_start_lag_ns", [])
    audit.check(len(finish) == len(lag) == workers, at, "Worker timing vector length mismatch")
    if finish:
        audit.check(equal(elapsed, max(finish) / 1e9), at, "Duration differs from last worker finish")
        audit.check(all(0 <= a <= b for a, b in zip(lag, finish)), at, "Invalid worker start lag")
    audit.check("closed-loop service time" in m.get("latency_scope", "") and "all successful operations" in m.get("latency_scope", ""), at, "Latency method changed")
    audit.check("endpoints, not peaks" in m.get("resource_scope", "") and "known RESP server PID" in m.get("resource_scope", ""), at, "Resource method changed")
    histogram(m, ops, at + "/measurement", audit)
    histogram(result.get("warmup", {}), 1000, at + "/warmup", audit)
    resource(m, at + "/measurement", audit, engine)
    resource(rec.get("open_resources", {}), at + "/reopen", audit, engine, new_server=engine in ("redis", "valkey"), split=True)
    audit.check(number(rec.get("open_seconds")) and rec["open_seconds"] > 0, at, "Reopen duration invalid")
    if "loading_polls" in rec:
        polls = rec["loading_polls"]
        audit.check(type(polls) is int and polls >= 0 if engine in ("redis", "valkey") else polls is None,
                    at, "Startup LOADING poll count differs from engine scope")
    elif engine in ("redis", "valkey"):
        audit.warn(at, "This source did not record startup LOADING polls; wait-path coverage cannot be inferred")
    audit.check("probe subprocess CPU is excluded" in rec.get("open_resource_scope", ""), at, "Recovery subprocess boundary missing")
    d = result.get("disk", {})
    audit.check(d.get("growth_bytes") == max(0, d.get("bytes_after", 0) - d.get("bytes_before", 0)), at, "File growth arithmetic mismatch")
    cp = result.get("checkpoint")
    if plan == "lifecycle":
        cp = cp or {}
        audit.check(cp.get("verified_keys") == keys and number(cp.get("seconds")) and cp["seconds"] > 0, at, "Checkpoint validation missing")
        resource(cp.get("resources", {}), at + "/checkpoint", audit, engine, split=True)
        audit.check("not a checkpoint/recovery peak" in cp.get("resources", {}).get("memory_scope", ""), at, "Checkpoint VmHWM scope missing")
    else: audit.check(cp is None, at, "Main run unexpectedly checkpointed")

def flatten(row, plan, errors):
    case, r = row.get("case", {}), row.get("result", {})
    m, rec = r.get("measurement", {}), r.get("recovery", {})
    lat, cp = m.get("latency_ns", {}), r.get("checkpoint") or {}
    out = dict(plan=plan, run_index=row.get("index"), **case, exit_code=row.get("exit_code"), validation_ok=not errors,
               validation_errors=json.dumps(errors, separators=(",", ":")) if errors else "", stderr=row.get("stderr", ""),
               unit="transactions/s" if case.get("workload") == "tx2" else "operations/s", completed=m.get("completed"), errors=m.get("errors"),
               latency_samples=lat.get("samples"), p999_admitted=lat.get("p999_admitted"), measurement_seconds=m.get("seconds"),
               operations_per_second=m.get("operations_per_second"), cpu_us_per_operation=scaled(m.get("cpu_ns_per_operation"), 1000),
               verified_keys=r.get("verification", {}).get("keys"), recovered_keys=rec.get("verified_keys"),
               logical_file_growth_bytes=r.get("disk", {}).get("growth_bytes"), checkpoint_seconds=cp.get("seconds"), recovery_seconds=rec.get("open_seconds"),
               recovery_loading_polls=rec.get("loading_polls"))
    out.update({q + "_us": scaled(lat.get(q), 1000) for q in ("p95", "p99", "p999")})
    for metric in ("rss", "pss"):
        for side in ("before", "after"): out[f"{metric}_{side}_mib"] = scaled(m.get(f"total_{metric}_kib_{side}"), 1024)
    for phase, interval in (("checkpoint", cp.get("resources", {})), ("recovery", rec.get("open_resources", {}))):
        out[phase + "_cpu_seconds"] = interval.get("cpu_seconds_total")
        for metric in ("rss", "pss"):
            for side in ("before", "after"): out[f"{phase}_{metric}_{side}_mib"] = scaled(interval.get(f"total_{metric}_kib_{side}"), 1024)
        for side in ("before", "after"):
            snap = interval.get("resources_" + side, {})
            for proc in ("client", "server"): out[f"{phase}_{proc}_lifetime_hwm_{side}_kib"] = (snap.get(proc) or {}).get("lifetime_rss_peak_kib")
    return out

def matrix(root, plan, receipt, environment, audit):
    folder = root / plan
    meta, complete = audit.read(folder / "manifest.json"), audit.read(folder / "COMPLETE.json")
    expected = {(rep, engine, w, n, p) for rep in range(3 if plan == "main" else 2)
                for engine in (ENGINES if plan == "main" else ENGINES[:2])
                for w, n, p in (SCENARIOS if plan == "main" else (SCENARIOS[1], SCENARIOS[2]))}
    plans = meta.get("runs", [])
    audit.check(meta.get("plan") == plan and meta.get("receipt") == receipt, plan, "Plan/build receipt mismatch")
    audit.check(meta.get("affinity") == sorted(environment.get("affinity", []))[:8] and bool(meta.get("affinity")), plan, "Runner CPU budget differs")
    audit.check(len(plans) == len(expected) and set(map(key, plans)) == expected, plan, "Plan does not contain the complete fixed matrix")
    audit.check(complete.get("runs") == len(expected) and complete.get("elf_sha256") == receipt.get("elf_sha256"), plan, "Completion marker/ELF mismatch")
    try: lines = (folder / "runs.jsonl").read_text().splitlines()
    except OSError as e: audit.check(False, plan, "Run file unavailable", str(e)); lines = []
    audit.check(len(lines) == len(expected), plan, "Retained row count mismatch", len(lines))
    output, seen, methods, previous = [], [], set(), None
    for i, line in enumerate(lines, 1):
        at, first_error = f"{plan}/run-{i}", len(audit.errors)
        try: row = json.loads(line)
        except ValueError as e:
            audit.check(False, at, "Invalid JSONL", str(e)); output.append(flatten(dict(index=i, stderr=line), plan, audit.errors[first_error:])); continue
        case = row.get("case", {}); seen.append(key(case))
        audit.check(row.get("index") == i and i <= len(plans) and case == plans[i - 1], at, "Run order/index/case mismatch")
        audit.check(row.get("tag") == meta.get("tag"), at, "Tag changed")
        start, end = row.get("started_unix"), row.get("finished_unix")
        audit.check(number(start) and number(end) and end >= start, at, "Invalid wall timestamps")
        if previous is not None and number(start): audit.check(start >= previous, at, "Runs overlap or wall clock moved backwards")
        previous = end if number(end) else previous
        try: validate_row(row, meta, receipt, plan, at, audit)
        except (TypeError, KeyError, ValueError, ZeroDivisionError) as e: audit.check(False, at, "Malformed record prevented full validation", str(e))
        m = row.get("result", {}).get("measurement", {})
        if m:
            methods.add((m.get("latency_scope"), m.get("resource_scope")))
        output.append(flatten(row, plan, audit.errors[first_error:]))
    audit.check(Counter(seen) == Counter(expected), plan, "Missing/duplicated/unexpected retained cases")
    audit.check(len(methods) <= 1, plan, "Measurement method changed within campaign")
    return output, meta

def provenance(root, args, audit):
    receipt, env = audit.read(root / "build-receipt.json"), audit.read(root / "environment.json")
    audit.check(receipt.get("git_head") == args.expected_source, "provenance", "Source differs from requested pin")
    audit.check(receipt.get("git_status") == "", "provenance", "Measured checkout was not clean")
    audit.check(bool(re.fullmatch(r"[0-9a-f]{64}", receipt.get("elf_sha256", ""))), "provenance", "Invalid ELF SHA256")
    tool = receipt.get("rustc", {})
    audit.check(isinstance(tool, dict) and tool.get("exit_code") == 0 and tool.get("stdout", "").startswith("rustc 1.100.0 "), "provenance", "Exact Rust toolchain not recorded")
    audit.check(env.get("independent_runner") is True, "provenance", "Not independent CI; local pilots must not be mixed")
    sources = receipt.get("source_sha256", {})
    required = ["src/" + f + ".rs" for f in ("store", "durable", "journal", "commit", "lib")]
    required += ["research/persistence-minimum-cost/bench/src/main.rs", "research/persistence-minimum-cost/bench/Cargo.lock", "research/persistence-minimum-cost/run.py", "benchmarks/src/resp.rs", "benchmarks/src/resources.rs"]
    audit.check(all(p in sources for p in required), "provenance", "Required source hashes missing")
    audit.check(all(isinstance(v, str) and re.fullmatch(r"[0-9a-f]{64}", v) for v in sources.values()), "provenance", "Invalid source digest")
    checked = 0
    if args.source_repo:
        def blob(commit, path): return subprocess.run(["git", "-C", str(args.source_repo), "show", f"{commit}:{path}"], capture_output=True)
        for path, expected in sources.items():
            r = blob(args.expected_source, path)
            audit.check(r.returncode == 0 and hashlib.sha256(r.stdout).hexdigest() == expected, "source/" + path, "Receipt differs from fixed Git blob")
            checked += r.returncode == 0
        for f in ("store", "durable", "journal", "commit", "lib"):
            r = blob(BASELINE, f"src/{f}.rs")
            audit.check(r.returncode == 0 and hashlib.sha256(r.stdout).hexdigest() == sources.get(f"research/persistence-minimum-cost/baseline/src/{f}.rs"), "baseline/" + f, "Frozen baseline differs from original main")
        lock = blob(args.expected_source, "research/persistence-minimum-cost/bench/Cargo.lock")
        audit.check(b'name = "hdrhistogram"\nversion = "7.6.0"' in lock.stdout, "provenance", "HDR version differs from reconstructed rule")
    else: audit.warn("provenance", "Source hashes only checked for consistency; --source-repo enables fixed Git blob verification")
    elf_scope = "Receipt/manifest/COMPLETE consistency only; actual CI executable bytes were not supplied"
    if args.binary:
        audit.check(sha(args.binary) == receipt.get("elf_sha256"), "provenance", "Actual ELF bytes differ")
        elf_scope = "Actual supplied CI executable independently SHA256 verified"
    else: audit.warn("provenance", elf_scope)
    for engine, version in (("redis", "8.12.0"), ("valkey", "9.2.1")):
        r = receipt.get(engine, {})
        audit.check(bool(re.fullmatch(r"[0-9a-f]{64}", r.get("sha256", ""))), "provenance", engine + " ELF digest missing")
        audit.check(r.get("version", {}).get("exit_code") == 0 and "v=" + version in r.get("version", {}).get("stdout", ""), "provenance", engine + " fixed version differs")
    return receipt, env, dict(source_git=args.expected_source, baseline_git=BASELINE, elf_sha256=receipt.get("elf_sha256"),
                             source_git_blobs_checked=checked, elf_verification_scope=elf_scope)

def groups(rows, lifecycle=False):
    data = defaultdict(list)
    for r in rows: data[tuple(r.get(f) for f in FIELDS[1:])].append(r)
    return [dict(zip(FIELDS[1:], k), retained_runs=len(v), all_rows_valid=all(r["validation_ok"] for r in v),
                 statistics={m: stat(r.get(m) for r in v) for m in (LIFE if lifecycle else METRICS)})
            for k, v in sorted(data.items(), key=lambda item: str(item[0]))]

def ratios(rows):
    lookup = {key(r): r for r in rows}
    output = []
    for workload, workers, payload in SCENARIOS:
        metrics = {}
        for metric in METRICS:
            pairs = []
            for rep in range(3):
                b = lookup.get((rep, "baseline", workload, workers, payload), {})
                c = lookup.get((rep, "candidate", workload, workers, payload), {})
                bv, cv = b.get(metric), c.get(metric)
                ratio = cv / bv if number(bv) and number(cv) and bv != 0 else None
                regression = None if ratio is None else ratio < 1 if metric == "operations_per_second" else ratio > 1
                pairs.append(dict(rep=rep, baseline=bv, candidate=cv, candidate_over_baseline=ratio, observed_regression=regression,
                                  both_rows_valid=b.get("validation_ok", False) and c.get("validation_ok", False)))
            bm, cm = stat(p["baseline"] for p in pairs)["median"], stat(p["candidate"] for p in pairs)["median"]
            metrics[metric] = dict(per_rep=pairs, paired_ratio_statistics=stat(p["candidate_over_baseline"] for p in pairs),
                                   ratio_of_medians=cm / bm if number(bm) and number(cm) and bm else None,
                                   paired_observations=sum(p["candidate_over_baseline"] is not None for p in pairs),
                                   observed_regression_repetitions=sum(p["observed_regression"] is True for p in pairs),
                                   preferred_direction="higher" if metric == "operations_per_second" else "lower")
        output.append(dict(workload=workload, workers=workers, payload=payload, metrics=metrics))
    return output

def write_csv(path, rows, lifecycle=False):
    fields = ["plan", "run_index", *FIELDS, "shards", "ops", "exit_code", "validation_ok", "completed", "errors", "verified_keys", "recovered_keys"]
    if lifecycle:
        fields += list(LIFE) + [f"{p}_{proc}_lifetime_hwm_{side}_kib" for p in ("checkpoint", "recovery") for proc in ("client", "server") for side in ("before", "after")]
    else: fields += ["unit", "latency_samples", "p999_admitted", "measurement_seconds", *METRICS, "rss_before_mib", "pss_before_mib", "logical_file_growth_bytes", "recovery_seconds", "recovery_cpu_seconds"]
    fields += ["recovery_loading_polls", "validation_errors", "stderr"]
    with path.open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=fields, extrasaction="ignore"); writer.writeheader(); writer.writerows(rows)

def display(x): return f"{x:,.3f}" if number(x) else "—"
def display_stat(s): return f"{display(s['median'])} [{display(s['min'])}, {display(s['max'])}]"

def markdown(s):
    a = s["validation"]
    lines = ["# Independent durable-path numerical review", "", f"Validation: **{'PASS' if a['valid'] else 'FAIL / incomplete'}**. {a['checks']} checks; {len(a['errors'])} errors; {len(a['warnings'])} warnings.", "",
             f"Source `{s['provenance']['source_git']}`; ELF `{s['provenance']['elf_sha256']}`.", "",
             "All retained rows, including failures and adverse results, remain in the CSVs. Available finite observations are described without a slow-run exclusion. Any validation failure prevents acceptance.", "",
             "## Main matrix", "", "Median [minimum, maximum] of per-run measurements; percentiles are not pooled. Three repeats do not establish statistical significance.", "",
             "| Workload | Workers | Bytes | Engine | Rate | CPU µs/op | P95 µs | P99 µs | P99.9 µs | Endpoint RSS MiB | Endpoint PSS MiB |",
             "|---|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|"]
    for g in s["main_groups"]: lines.append(f"| {g['workload']} | {g['workers']} | {g['payload']} | {g['engine']} | " + " | ".join(display_stat(g["statistics"][m]) for m in METRICS) + " |")
    lines += ["", "Rate is transactions/s for tx2; other rates are operations/s. tx2 is blind atomic double-write. Mixed50 percentiles combine equal reads and writes. CPU covers the complete client and known server; RSS/PSS are endpoints.", "",
              "## Paired candidate / baseline ratios", "", "Median same-repeat ratios; parentheses count raw regressions among three repeat pairs. Higher throughput is favorable; lower other metrics is favorable. This is descriptive, without a winner or significance label.", "",
              "| Workload | Workers | Bytes | Throughput ratio | CPU ratio | P95 ratio | P99 ratio | P99.9 ratio | RSS ratio | PSS ratio |",
              "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for p in s["paired_candidate_baseline"]:
        cells = [f"{display(p['metrics'][m]['paired_ratio_statistics']['median'])} ({p['metrics'][m]['observed_regression_repetitions']}/{p['metrics'][m]['paired_observations']})" for m in METRICS]
        lines.append(f"| {p['workload']} | {p['workers']} | {p['payload']} | " + " | ".join(cells) + " |")
    lines += ["", "## Lifecycle matrix", "", "Two repeats, separately measured. Recovery opens the just-written checkpoint. CPU and endpoint memory are not throughput or transient peaks. Per-run VmHWM is preserved as a process-lifetime OS reading.", "",
              "| Engine | Bytes | Checkpoint s | Checkpoint CPU s | Checkpoint RSS before→after MiB | Checkpoint PSS before→after MiB | Reopen s | Reopen CPU s | Reopen RSS before→after MiB | Reopen PSS before→after MiB |",
              "|---|---:|---:|---:|---|---|---:|---:|---|---|"]
    for g in s["lifecycle_groups"]:
        cells, st = [], g["statistics"]
        for p in ("checkpoint", "recovery"):
            cells += [display_stat(st[p + "_seconds"]), display_stat(st[p + "_cpu_seconds"])]
            cells += [display_stat(st[f"{p}_{m}_before_mib"]) + " → " + display_stat(st[f"{p}_{m}_after_mib"]) for m in ("rss", "pss")]
        lines.append(f"| {g['engine']} | {g['payload']} | " + " | ".join(cells) + " |")
    lines += ["", "## Interpretation boundaries", ""] + ["- " + b for b in s["boundaries"]]
    for label in ("errors", "warnings"):
        if a[label]: lines += ["", "## Validation " + label, ""] + [f"- `{v['location']}`: {v['message']}" for v in a[label]]
    return "\n".join(lines) + "\n"

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--artifact", type=Path, required=True, help="unpacked durable-evidence root")
    p.add_argument("--output", type=Path, required=True, help="new output directory")
    p.add_argument("--expected-source", required=True, help="exact 40-digit measured Git SHA")
    p.add_argument("--source-repo", type=Path, help="Git checkout containing the source pin")
    p.add_argument("--binary", type=Path, help="optional actual CI executable for independent rehash")
    args = p.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", args.expected_source): p.error("expected source must be a full 40-digit SHA")
    args.output.mkdir(parents=True, exist_ok=False)
    audit = Audit()
    receipt, env, prov = provenance(args.artifact, args, audit)
    main_rows, mm = matrix(args.artifact, "main", receipt, env, audit)
    life_rows, lm = matrix(args.artifact, "lifecycle", receipt, env, audit)
    audit.check(mm.get("tag") == lm.get("tag"), "campaign", "Main/lifecycle candidate tags differ")
    inputs = [args.artifact / name for name in ("build-receipt.json", "environment.json")]
    inputs += [args.artifact / plan / name for plan in ("main", "lifecycle") for name in ("manifest.json", "runs.jsonl", "COMPLETE.json")]
    boundaries = ["Only this independent CI artifact is included; local pilots, profiles and syscall-fault probes are not pooled into timing rows.",
        "Each main run has 100,000 samples: about 100 upper-tail samples for P99.9. This gate does not establish an SLO confidence bound.",
        "Closed-loop fixed-count workers finish at different times. This is not a fixed-arrival workload or constant-concurrency saturation proof.",
        "Candidate/baseline share the Nazo durability contract. Kevy is a conditional successful-path comparator; its audited sync-error visibility differs and multi-shard durable atomic writes are excluded.",
        "Redis/Valkey include client, RESP, TCP and server work; those comparisons do not identify a local-table algorithm advantage.",
        "AOF automatic rewrite is disabled during bounded append-only runs. Separate Nazo lifecycle observations do not establish equal competitor maintenance costs.",
        "Full payload and cardinality are checked before and after reopen. Embedded engines close cleanly; RESP is killed after acknowledgements. No power-loss proof is claimed.",
        "CPU includes the full client/server process scope and observation overhead. Reopen adds new server cumulative CPU but excludes the --version probe subprocess CPU.",
        "RSS/PSS are endpoints. VmHWM is a process-lifetime OS reading, not a checkpoint/recovery peak; separate process high-water marks cannot be added as a simultaneous peak.",
        "Three main or two lifecycle repeats support descriptive medians/ranges only; there is no winning classification or significance claim.", prov["elf_verification_scope"]]
    summary = dict(schema=1, provenance=prov, input_sha256={str(f.relative_to(args.artifact)): sha(f) for f in inputs if f.is_file()},
        validation=dict(valid=not audit.errors, checks=audit.checks, errors=audit.errors, warnings=audit.warnings, main_retained_runs=len(main_rows), lifecycle_retained_runs=len(life_rows)),
        main_groups=groups(main_rows), paired_candidate_baseline=ratios(main_rows), lifecycle_groups=groups(life_rows, True), boundaries=boundaries)
    write_csv(args.output / "main_runs.csv", main_rows)
    write_csv(args.output / "lifecycle_runs.csv", life_rows, True)
    (args.output / "summary.json").write_text(json.dumps(summary, indent=2, ensure_ascii=False, allow_nan=False) + "\n")
    (args.output / "summary.md").write_text(markdown(summary))
    print(json.dumps(dict(output=str(args.output), **summary["validation"]), ensure_ascii=False))
    return 0 if not audit.errors else 2

if __name__ == "__main__": sys.exit(main())
