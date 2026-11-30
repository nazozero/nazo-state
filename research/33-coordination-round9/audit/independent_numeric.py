#!/usr/bin/env python3
"""Independent, read-only P9 arithmetic review; never runs a benchmark.

This file deliberately does not import the producer's summarizer. It acquires
the existing common flock itself and pins its analysis to guest CPU 0. Outputs
are confined to this audit directory. An attempted receipt is not a failure.
"""
from __future__ import annotations

import argparse
import bisect
import collections
import csv
import datetime
import fcntl
import gzip
import hashlib
import io
import json
import math
import os
from pathlib import Path
import re
import statistics
import subprocess
import time

HERE = Path(__file__).resolve().parents[1]
ROOT = HERE.parents[1]
AUDIT = HERE / "audit"
ERRORS: list[dict] = []
WARNINGS: list[dict] = []
MANIFEST: dict[str, str] = {}
CHECKS = collections.Counter()


def digest(raw: bytes) -> str:
    return hashlib.sha256(raw).hexdigest()


def read(path: Path) -> bytes:
    raw = path.read_bytes()
    MANIFEST[str(path.relative_to(ROOT))] = digest(raw)
    return raw


def require(value: bool, message: str) -> None:
    CHECKS["assertions"] += 1
    if not value:
        raise ValueError(message)


def integer(value, label: str, minimum: int = 0) -> int:
    require(type(value) is int and value >= minimum, f"{label}: invalid integer {value!r}")
    return value


def equal(actual, expected, label: str) -> None:
    require(actual == expected, f"{label}: {actual!r} != {expected!r}")


def close(actual, expected, label: str) -> None:
    if actual is None or expected is None:
        equal(actual, expected, label)
        return
    require(isinstance(actual, (int, float)) and not isinstance(actual, bool), label + ": not numeric")
    require(math.isfinite(actual) and math.isfinite(expected), label + ": nonfinite")
    require(math.isclose(actual, expected, rel_tol=1e-12, abs_tol=1e-12),
            f"{label}: {actual!r} != independently derived {expected!r}")


def histogram(d, count: int, normal: bool, role: str) -> dict:
    """Cumulative bins + binary search, without expanding or averaging samples."""
    if count == 0:
        if normal:
            equal(d["samples"], 0, role + " empty sample count")
            equal(d["histogram"], [], role + " empty histogram")
        else:
            equal(d, None, role + " empty durable distribution")
        return {}
    equal(d["samples"], count, role + " samples")
    bins = d["histogram" if normal else "exact_histogram_ns"]
    require(isinstance(bins, list) and len(bins) > 0, role + " absent bins")
    values, cumulative, total, previous = [], [], 0, -1
    for pair in bins:
        require(isinstance(pair, list) and len(pair) == 2, role + " malformed bin")
        value = integer(pair[0], role + " bin value")
        amount = integer(pair[1], role + " bin count", 1)
        require(value > previous, role + " nonincreasing bins")
        previous, total = value, total + amount
        values.append(value)
        cumulative.append(total)
    equal(total, count, role + " histogram total")
    CHECKS["histograms"] += 1
    CHECKS["histogram_bins"] += len(values)
    CHECKS["latency_samples"] += total
    CHECKS["qualified_p999_histograms" if count >= 100_000 else "below_100k_p999_histograms"] += 1
    q = lambda num, den: values[bisect.bisect_left(cumulative, (count * num + den - 1) // den)]
    expected = {"p95_ns": q(95, 100), "p99_ns": q(99, 100),
                "p999_ns": q(999, 1000) if count >= 100_000 else None,
                "max_ns": values[-1]}
    if normal:
        expected.update(p50_ns=q(1, 2), empirical_p999_ns=q(999, 1000),
                        p999_minimum_100k=count >= 100_000)
        equal(d["quantile"], "nearest-rank", role + " quantile definition")
        equal(d["scope"], "closed-loop service time; no timer subtraction", role + " timing scope")
    for name, value in expected.items():
        equal(d[name], value, role + " " + name)
        CHECKS["quantile_and_gate_fields"] += 1
    return {k: v for k, v in d.items() if k not in ("histogram", "exact_histogram_ns")}


def cpu_checks(d: dict, normal: bool, wall: int) -> tuple[dict, list[str]]:
    workers = d["workers"]
    if normal:
        pbefore, pafter, pcpu = (d[x] for x in ("phase_cpu_before_ns", "phase_cpu_after_ns", "phase_cpu_ns"))
        spans = [(w["cpu_before_ns"], w["cpu_after_ns"], w["cpu_ns"],
                  w["finish_ns"] - w["start_lag_ns"]) for w in workers]
    else:
        pbefore, pafter, pcpu = (d[x] for x in ("process_cpu_before_ns", "process_cpu_after_ns", "process_cpu_ns"))
        spans = [(w["thread_cpu_before_ns"], w["thread_cpu_after_ns"], w["thread_cpu_ns"],
                  w["end_offset_ns"] - w["start_offset_ns"]) for w in workers]
    reasons = []
    flat = [pbefore, pafter, pcpu] + [v for row in spans for v in row[:3]]
    if any(type(v) is not int or v < 0 for v in flat):
        reasons.append("missing_or_invalid_clock")
    else:
        if pafter < pbefore or pcpu != pafter - pbefore:
            reasons.append("process_delta")
        if any(b < a or b - a != c for a, b, c, _ in spans):
            reasons.append("thread_delta")
        if any(c > interval for _, _, c, interval in spans):
            reasons.append("thread_cpu_exceeds_enclosing_wall")
        if sum(c for _, _, c, _ in spans) > pcpu:
            reasons.append("thread_sum_exceeds_process_cpu")
        if pcpu > wall * 9:
            reasons.append("process_cpu_exceeds_nine_cpu_capacity")
    thread_sum = (sum(s[2] for s in spans)
                  if all(type(s[2]) is int for s in spans) else None)
    return dict(process_before=pbefore, process_after=pafter, process_delta=pcpu,
                worker_sum=thread_sum,
                worker_brackets=[dict(before=a, after=b, delta=c, wall=duration)
                                 for a, b, c, duration in spans]), reasons


def inspect_record(job: dict, receipt: dict, d: dict) -> dict:
    normal = job["panel"] == "normal"
    argv = job["argv"]
    equal(d["correct"], True, "oracle")
    equal(d["operations"], job["operations"], "public calls")
    equal(d["pass"], job["phase"], "pass")
    equal(d["backend" if normal else "engine"], job["backend"], "backend")
    count = integer(d["operations"], "operations", 1)
    if normal:
        threads, ops, percentage = int(argv[4]), int(argv[5]), int(argv[6])
        expected_fields = {"mode": argv[0], "operation": argv[2], "pattern": argv[3],
                           "threads": threads, "operations_per_thread": ops,
                           "read_percent": percentage, "payload_bytes": int(argv[7]),
                           "keys": int(argv[9]), "shards": int(argv[10]), "payload_kind": argv[11]}
        for key, value in expected_fields.items():
            equal(d[key], value, key)
        require(ops % 100 == 0, "role count formula requires full 100-call periods")
        read_per_worker = ops // 100 * percentage
        writes_per_worker = ops - read_per_worker
        reads, writes = d["completed_reads"], d["completed_writes"]
        keys_per_write = (256 if argv[2] == "all256-point" else
                          1 if argv[2] == "point" else 2)
        equal(d["write_keys_per_call"], keys_per_write, "write keys per call")
        equal(d["read_contract"], "transaction Keep with write guards" if argv[2] in ("pair", "txchurn")
              else "ordinary borrowed point read", "read role contract")
        equal(d["census"], None, "normal performance census disabled")
        equal(d["phases"], None, "normal performance phase instrumentation disabled")
        equal(d["coordinator_pin_ok"], True, "coordinator affinity")
        require(all(i in d["allowed_cpus"] for i in range(threads + 1)), "required CPU set")
        wall = integer(d["phase_ns"], "phase wall", 1)
        throughput = d["ops_per_s"]
    else:
        threads, ops, percentage = int(argv[1]), int(argv[2]), int(argv[4])
        for key, value in {"workers_count": threads, "operations_per_worker": ops,
                           "shards": int(argv[3]), "read_percent": percentage}.items():
            equal(d[key], value, key)
        writes_per_worker = (ops + 1) // 2 if percentage == 50 else ops
        read_per_worker = ops - writes_per_worker
        reads, writes = d["reads"], d["acknowledged_writes"]
        wall = integer(d["wall_ns"], "durable phase wall", 1)
        throughput = d["operations_per_second"]
        require(d["filesystem_type"] not in (0x01021994, 0x858458F6), "durable memory filesystem")
        require(Path(d["directory"]).is_absolute() and str(d["directory"]).startswith("/workspace/"),
                "durable directory scope")
        equal(str(Path(d["directory"]).parent), receipt["command"][-1], "durable parent CLI")
        integer(d["wal_bytes"], "WAL bytes", 1)
        for key in ("sync_before_ack", "all_acknowledged_versions_clean_reopen_verified",
                    "writers_own_logically_disjoint_pairs", "random_state_routing_varies_between_processes"):
            equal(d["contract"][key], True, "durable " + key)
        equal(d["contract"]["power_loss_test"], False, "clean reopen is not power loss")
        equal(d["contract"]["native_clone"], False, "native ownership")
        equal(d["contract"]["warmup_operations"], 0, "durable warmup")
        for key, value in d["lifecycle_ns"].items():
            integer(value, "lifecycle " + key)
    equal(count, threads * ops, "total fixed calls")
    equal(reads, threads * read_per_worker, "expected read-role calls")
    equal(writes, threads * writes_per_worker, "expected write-role calls")
    equal(reads + writes, count, "role count conservation")
    workers = d["workers"]
    equal(len(workers), threads, "worker inventory")
    for i, worker in enumerate(workers):
        equal(worker["thread" if normal else "worker"], i, "worker identity/order")
        equal(worker["cpu"], i + 1, "worker affinity CPU")
        equal(worker["reads"], read_per_worker, "worker read calls")
        equal(worker["writes"], writes_per_worker, "worker write calls")
        begin, end = (worker["start_lag_ns"], worker["finish_ns"]) if normal else (
            worker["start_offset_ns"], worker["end_offset_ns"])
        integer(begin, "worker start")
        require(type(end) is int and end >= begin, "worker reversed wall interval")
        if normal:
            equal(worker["pin_ok"], True, "worker affinity")
            require(end <= wall, "worker finish outside joined phase")
            for role, index in (("voluntary", 0), ("involuntary", 1)):
                delta = worker["switches_after"][index] - worker["switches_before"][index]
                equal(worker[role + "_switches"], delta, "switch counter delta")
        else:
            equal(worker["elapsed_ns"], end - begin, "worker enclosing wall delta")
    close(throughput, count * 1e9 / wall, "throughput")
    cpu, cpu_reasons = cpu_checks(d, normal, wall)
    process_cpu, thread_cpu = cpu["process_delta"], cpu["worker_sum"]
    cpu_per_call = process_cpu / count if type(process_cpu) is int else None
    close(d["phase_cpu_ns_per_op" if normal else "process_cpu_ns_per_operation"],
          cpu_per_call, "raw CPU/op")
    distributions = {role: histogram(d[role + "_latency"], amount if job["phase"] == "latency" else 0,
                                    normal, role)
                     for role, amount in (("read", reads), ("write", writes))}
    metrics = dict(throughput=throughput, cpu_ns_op=cpu_per_call,
                   worker_cpu_ns_op=thread_cpu / count if thread_cpu is not None else None,
                   rss_kib=d["memory_ready"].get("rss_kib") if normal else None,
                   pss_kib=d["memory_ready"].get("pss_kib") if normal else None)
    for role, dist in distributions.items():
        for name in ("p95", "p99", "p999"):
            metrics[f"{role}_{name}_ns"] = dist.get(name + "_ns")
    resource_notes = []
    if normal:
        for kind in ("voluntary", "involuntary"):
            deltas = [w[kind + "_switches"] for w in workers]
            metrics[kind + "_per_op"] = sum(deltas) / count
            if any(v < 0 for v in deltas):
                resource_notes.append("negative " + kind + " context-switch delta")
        ends = [w["finish_ns"] for w in workers]
        metrics["worker_finish_span_ns"] = max(ends) - min(ends)
        sched = []
        for w in workers:
            try:
                a, b = ([int(v) for v in w["scheduler_" + when]["raw"].split()]
                        for when in ("before", "after"))
                if len(a) != 3 or len(b) != 3 or any(y < x for x, y in zip(a, b)):
                    raise ValueError("invalid scheduler delta")
                sched.append([y - x for x, y in zip(a, b)])
            except (KeyError, TypeError, AttributeError, ValueError):
                resource_notes.append("scheduler delta unavailable for worker " + str(w["thread"]))
        if len(sched) == threads:
            metrics["scheduler_runtime_ns_op"] = sum(v[0] for v in sched) / count
            metrics["scheduler_runqueue_ns_op"] = sum(v[1] for v in sched) / count
        memories = [d[k] for k in ("memory_before", "memory_ready", "memory_before_drop", "memory_after_drop")]
        hwms = [m.get("hwm_kib") for m in memories]
        if any(a is not None and b is not None and b < a for a, b in zip(hwms, hwms[1:])):
            resource_notes.append("nonmonotone VmHWM endpoints; retained without repair")
    return dict(id=job["id"], panel=job["panel"], case=job["case"], backend=job["backend"],
                phase=job["phase"], repeat=job["repeat"], operations=count, reads=reads, writes=writes,
                wall_ns=wall, cpu_qualified=not cpu_reasons, cpu_issues=cpu_reasons,
                cpu_windows=cpu, metrics=metrics, read_latency=distributions["read"],
                write_latency=distributions["write"], resource_notes=resource_notes)


def pair_rows(rows: list[dict], plan: dict) -> list[dict]:
    lookup = {(r["case"], r["phase"], r["repeat"], r["backend"]): r for r in rows}
    comparisons = []
    cases = plan["normal_cases"] + [dict(c, backends=["f8", "candidate"]) for c in plan["durable_cases"]]
    for case in cases:
        for upper, lower in (("candidate", "f8"), ("reverse", "f8"), ("candidate", "reverse"),
                             ("candidate", "kevy"), ("kevy", "f8")):
            if not {upper, lower}.issubset(case["backends"]):
                continue
            for phase in ("throughput", "latency"):
                by_metric = collections.defaultdict(list)
                for rep in range(3):
                    a, b = (lookup.get((case["name"], phase, rep, name)) for name in (upper, lower))
                    if a is None or b is None:
                        continue
                    for metric, x in a["metrics"].items():
                        is_tail = metric.endswith(("_p95_ns", "_p99_ns", "_p999_ns"))
                        if (phase == "latency") != is_tail:
                            continue
                        y = b["metrics"].get(metric)
                        if x is None or y is None or y == 0:
                            continue
                        by_metric[metric].append(dict(repeat=rep, numerator_id=a["id"], denominator_id=b["id"],
                            numerator=x, denominator=y, ratio=x / y,
                            cpu_qualified=a["cpu_qualified"] and b["cpu_qualified"]))
                for metric, pairs in sorted(by_metric.items()):
                    ratios = [p["ratio"] for p in pairs]
                    full = len(pairs) == 3 and {p["repeat"] for p in pairs} == {0, 1, 2}
                    adverse = [r < 1 if metric == "throughput" else r > 1 for r in ratios]
                    comparisons.append(dict(case=case["name"], phase=phase, numerator=upper, denominator=lower,
                        metric=metric, pairs=pairs, observed_pair_count=len(pairs), complete_three=full,
                        observed_median=statistics.median(ratios), minimum=min(ratios), maximum=max(ratios),
                        three_repeat_median=statistics.median(ratios) if full else None,
                        all_cpu_qualified=all(p["cpu_qualified"] for p in pairs),
                        three_repeat_adverse=full and all(adverse),
                        three_repeat_favorable=full and all(not bad and r != 1 for bad, r in zip(adverse, ratios))))
    return comparisons


def check_root_summary(rows: list[dict], plan: dict) -> dict:
    path = HERE / "results/processed/summary.json"
    if not path.exists():
        return {"status": "not yet available"}
    try:
        supplied = json.loads(read(path))
    except (OSError, ValueError) as error:
        return {"status": "unavailable or being written", "detail": repr(error)}
    ours = {r["id"]: r for r in rows}
    root_ids = [r["id"] for r in supplied["rows"]]
    differences = []
    if len(root_ids) != len(set(root_ids)):
        differences.append({"detail": "duplicate root row IDs"})
    for r in supplied["rows"]:
        if r["id"] not in ours:
            differences.append({"id": r["id"], "detail": "root row is not independently valid in this snapshot"})
            continue
        q = ours[r["id"]]
        try:
            for key in ("id", "panel", "case", "backend", "phase", "repeat", "operations", "reads", "writes", "cpu_qualified"):
                equal(r[key], q[key], "root " + key)
            equal(set(r["metrics"]), set(q["metrics"]), "root metric inventory")
            for key, value in q["metrics"].items():
                close(r["metrics"][key], value, "root " + key)
            for role in ("read", "write"):
                equal(r[role + "_latency"], q[role + "_latency"], "root role quantiles")
            CHECKS["root_summary_rows"] += 1
        except (ValueError, KeyError, TypeError) as error:
            differences.append({"id": r["id"], "detail": str(error)})
    # A prefix summary can legitimately cover fewer completed rows. Compare its
    # ratios to this same row subset, not to subsequently completed observations.
    subset = [ours[i] for i in root_ids if i in ours]
    expected = {(c["case"], c["phase"], c["numerator"], c["denominator"], c["metric"]): c
                for c in pair_rows(subset, plan)}
    comparison_keys = [tuple(c[k] for k in ("case", "phase", "numerator", "denominator", "metric"))
                       for c in supplied["comparisons"]]
    if len(comparison_keys) != len(set(comparison_keys)):
        differences.append({"detail": "duplicate root comparison keys"})
    # The producer promises four comparison directions. Our extra direct
    # candidate/Kevy direction is retained even if absent from its summary.
    required = {key for key in expected if key[2:4] != ("candidate", "kevy")}
    absent = sorted(required - set(comparison_keys))
    if absent:
        differences.append({"detail": "missing promised root comparisons", "keys": absent})
    for c in supplied["comparisons"]:
        key = tuple(c[k] for k in ("case", "phase", "numerator", "denominator", "metric"))
        try:
            q = expected[key]
            equal(c["count"], q["observed_pair_count"], "root ratio pair count")
            close(c["median"], q["observed_median"], "root direct-ratio median")
            for name in ("minimum", "maximum"):
                close(c[name], q[name], "root ratio " + name)
            equal(c["all_cpu_qualified"], q["all_cpu_qualified"], "root pair CPU qualification")
            rp = {p["repeat"]: p for p in c["pairs"]}
            equal(len(rp), len(c["pairs"]), "root duplicate repeat pairs")
            equal(set(rp), {p["repeat"] for p in q["pairs"]}, "root matched repeat IDs")
            for p in q["pairs"]:
                for name in ("numerator", "denominator", "ratio"):
                    close(rp[p["repeat"]][name], p[name], "root paired " + name)
                equal(rp[p["repeat"]]["cpu_qualified"], p["cpu_qualified"], "root pair flag")
            ratios = [p["ratio"] for p in q["pairs"]]
            equal(c["all_gt_one"], all(x > 1 for x in ratios), "root ratio direction >1")
            equal(c["all_lt_one"], all(x < 1 for x in ratios), "root ratio direction <1")
            CHECKS["root_summary_comparisons"] += 1
        except (ValueError, KeyError, TypeError) as error:
            differences.append({"comparison": key, "detail": str(error)})
    equal(supplied["complete"], len(supplied["rows"]), "root row count")
    equal(supplied["expected_jobs"], len(plan["jobs"]), "root planned job count")
    equal(supplied["completed_operations"], sum(r["operations"] for r in subset), "root completed calls")
    equal(supplied["cpu_qualified"], sum(r["cpu_qualified"] for r in subset), "root qualified CPU count")
    return dict(status="matching" if not differences else "differences", rows=len(root_ids),
                coverage_same_as_audit=set(root_ids) == set(ours), differences=differences)


def check_presentation(rows: list[dict], comparisons: list[dict]) -> dict:
    """Read rendered cells/CSV as claims; derive them from independently read raw."""
    path = HERE / "results/processed/TABLES.md"
    if not path.exists():
        return {"status": "not yet available"}
    differences = []
    observed, case, kind = {}, None, None
    for line in read(path).decode().splitlines():
        if line.startswith("## "):
            case, kind = line[3:], None
        if not line.startswith("|"):
            continue
        cells = [v.strip() for v in line.strip("|").split("|")]
        if cells[0] in ("Backend", "Pair"):
            kind = cells[0]
            continue
        if cells[0].startswith("---"):
            continue
        key = (case, kind, cells[0])
        if key in observed:
            differences.append({"detail": "duplicate markdown row", "key": key})
        observed[key] = cells[1:]
    expected = {}
    groups = collections.defaultdict(list)
    for row in rows:
        groups[row["case"], row["backend"], row["phase"]].append(row)
    def display(values, scale=1):
        valid = [v / scale for v in values if v is not None]
        if not valid:
            return "—"
        require(len(valid) == 3, "presentation requires complete three-repeat cells")
        return f"{statistics.median(valid):.6g} [{min(valid):.6g}, {max(valid):.6g}]"
    for (case, backend, phase), group in groups.items():
        if phase != "throughput":
            continue
        latency = groups[case, backend, "latency"]
        metrics = lambda data, key, scale=1: display([r["metrics"].get(key) for r in data], scale)
        expected[case, "Backend", backend] = [metrics(group, "throughput", 1e6),
            metrics(group, "cpu_ns_op") + (" †" if not all(r["cpu_qualified"] for r in group) else ""),
            " / ".join(metrics(latency, "read_" + q + "_ns", 1000) for q in ("p99", "p999")),
            " / ".join(metrics(latency, "write_" + q + "_ns", 1000) for q in ("p99", "p999"))]
    paired = collections.defaultdict(dict)
    for comparison in comparisons:
        if (comparison["numerator"], comparison["denominator"]) == ("candidate", "kevy"):
            continue
        paired[comparison["case"], comparison["numerator"], comparison["denominator"]][comparison["metric"]] = comparison
    for (case, numerator, denominator), metrics in paired.items():
        def ratio(name):
            return display([p["ratio"] for p in metrics[name]["pairs"]]) if name in metrics else "—"
        expected[case, "Pair", numerator + "/" + denominator] = [ratio("throughput"), ratio("cpu_ns_op"),
            " / ".join(ratio("read_" + q + "_ns") for q in ("p99", "p999")),
            " / ".join(ratio("write_" + q + "_ns") for q in ("p99", "p999"))]
    if set(expected) != set(observed):
        differences.append({"detail": "markdown row inventory", "missing": sorted(set(expected)-set(observed)),
                            "extra": sorted(set(observed)-set(expected))})
    for key in set(expected) & set(observed):
        if observed[key] != expected[key]:
            differences.append({"detail": "markdown numerical/qualification cells", "key": key,
                                "observed": observed[key], "expected": expected[key]})
    csv_path = HERE / "results/processed/observations.csv"
    csv_count = None
    if not csv_path.exists():
        differences.append({"detail": "published observations.csv absent"})
    else:
        supplied = list(csv.DictReader(io.StringIO(read(csv_path).decode())))
        csv_count = len(supplied)
        lookup = {r["id"]: r for r in rows}
        ids = [r["id"] for r in supplied]
        if len(ids) != len(set(ids)) or set(ids) != set(lookup):
            differences.append({"detail": "CSV row inventory"})
        for record in supplied:
            try:
                own = lookup[record["id"]]
                for key in ("id", "panel", "case", "repeat", "backend", "phase", "operations", "reads", "writes", "cpu_qualified"):
                    equal(record[key], str(own[key]), "CSV " + key)
                for key in set(record) - {"id", "panel", "case", "repeat", "backend", "phase", "operations", "reads", "writes", "cpu_qualified"}:
                    close(float(record[key]) if record[key] else None, own["metrics"].get(key), "CSV " + key)
            except (ValueError, KeyError, TypeError) as error:
                differences.append({"detail": "CSV row value", "id": record.get("id"), "error": str(error)})
    return dict(status="matching" if not differences else "differences", markdown_rows=len(observed),
                markdown_numeric_cells=sum(len(v) for v in observed.values()), csv_rows=csv_count,
                differences=differences)


def snapshot(require_binaries: bool) -> dict:
    plan_raw = read(HERE / "PLAN.json")
    plan, frozen = json.loads(plan_raw), json.loads(read(HERE / "validation/FROZEN.json"))
    equal(digest(plan_raw), frozen["plan_sha256"], "frozen plan")
    equal(frozen["normal_features"], [], "normal feature set")
    source_checks = []
    for name, expected in frozen["inputs"].items():
        try:
            raw = read(ROOT / name)
            equal(digest(raw), expected, "current frozen input " + name)
            git = subprocess.run(["git", "show", frozen["source_commit"] + ":" + name],
                                 cwd=ROOT, capture_output=True, check=False)
            require(git.returncode == 0, "frozen Git input unavailable " + name)
            equal(digest(git.stdout), expected, "Git source binding " + name)
            source_checks.append({"path": name, "sha256": expected, "current_and_git_match": True})
        except (OSError, ValueError) as error:
            ERRORS.append({"input": name, "detail": str(error)})
    jobs = plan["jobs"]
    equal([j["id"] for j in jobs], [f"{i:03d}" for i in range(len(jobs))], "unique contiguous job IDs")
    equal(len(jobs), plan["expected_jobs"], "expected job count")
    equal(len(jobs), 330, "reviewed P9 campaign size")
    equal(sum(j["operations"] for j in jobs), plan["expected_operations"], "expected timed calls")
    equal(plan["expected_operations"], 183_900_000, "reviewed P9 timed-call contract")
    equal(collections.Counter(j["panel"] for j in jobs), {"normal": 294, "durable": 36},
          "reviewed panel inventory")
    group_keys = {(j["panel"], j["case"], j["phase"], j["repeat"], j["backend"]) for j in jobs}
    equal(len(group_keys), len(jobs), "unique workload/repeat/backend cells")
    rawdir = HERE / "results/formal"
    known_ids = {j["id"] for j in jobs}
    extra = [p.name for p in rawdir.glob("*.receipt.json") if p.name.split(".")[0] not in known_ids]
    require(not extra, "unexpected receipt IDs " + repr(extra))
    rows, missing, attempted, failures, invalid, receipts, binary_paths = [], [], [], [], [], [], {}
    for job in jobs:
        path = rawdir / (job["id"] + ".receipt.json")
        if not path.exists():
            missing.append(job["id"])
            continue
        try:
            receipt = json.loads(read(path))
            equal(receipt["job"], job, "receipt exact job")
            equal(receipt["plan_sha256"], frozen["plan_sha256"], "receipt plan SHA")
            equal(receipt["elf_sha256"], frozen["binaries"][job["binary"]], "receipt ELF SHA")
            equal(receipt["shared_lock"], True, "receipt cooperative lock")
            cmd = receipt["command"]
            equal(Path(cmd[0]).name, job["binary"], "invoked binary filename")
            binary_paths.setdefault(job["binary"], set()).add(str(Path(cmd[0]).resolve()))
            equal(cmd[1:-1] if job["panel"] == "durable" else cmd[1:],
                  job["argv"][:-1] if job["panel"] == "durable" else job["argv"], "exact command")
            receipts.append(dict(id=job["id"], status=receipt["status"],
                                 started_wall=receipt.get("started_wall"), finished_wall=receipt.get("finished_wall")))
            if receipt["status"] == "attempted":
                attempted.append(dict(id=job["id"], status="attempted: in progress or completion unreported"))
                continue
            captures = {}
            for kind in ("stdout", "stderr"):
                if kind + "_sha256" in receipt:
                    packed = read(rawdir / (job["id"] + "." + kind + ".gz"))
                    raw = gzip.decompress(packed)
                    equal(digest(raw), receipt[kind + "_sha256"], kind + " decoded SHA")
                    captures[kind] = raw
                    CHECKS["lossless_archives"] += 1
            if receipt["status"] != "complete":
                failures.append(dict(id=job["id"], status=receipt["status"], returncode=receipt.get("returncode"),
                                     timeout=receipt.get("timeout", False), detail=receipt.get("launch_error", receipt.get("validation_error"))))
                continue
            equal(receipt["returncode"], 0, "complete child exit")
            require(not receipt.get("timeout", False), "complete timeout contradiction")
            require(set(captures) == {"stdout", "stderr"}, "complete raw capture inventory")
            require(receipt["elapsed_seconds"] > 0, "subprocess elapsed")
            record = json.loads(captures["stdout"])
            row = inspect_record(job, receipt, record)
            require(row["wall_ns"] <= receipt["elapsed_seconds"] * 1e9, "phase exceeds whole subprocess")
            rows.append(row)
            CHECKS["validated_run_records"] += 1
        except (OSError, ValueError, KeyError, TypeError, IndexError, EOFError) as error:
            issue = dict(id=job["id"], detail=str(error))
            invalid.append(issue)
            ERRORS.append(issue)
    # All binaries live in the same frozen directory in this campaign. Missing
    # binaries are explicit, not silently replaced by freshly compiled files.
    parent_dirs = {str(Path(p).parent) for paths in binary_paths.values() for p in paths}
    binary_checks = []
    for name, expected in frozen["binaries"].items():
        candidates = binary_paths.get(name, set()) or {str(Path(parent) / name) for parent in parent_dirs}
        checks = []
        for candidate in sorted(candidates):
            path = Path(candidate)
            if not path.exists():
                checks.append(dict(path=candidate, available=False))
                continue
            # Stream ELF hashing; do not put a large binary into the JSON report.
            h = hashlib.sha256()
            with path.open("rb") as stream:
                for part in iter(lambda: stream.read(1 << 20), b""):
                    h.update(part)
            actual = h.hexdigest()
            checks.append(dict(path=candidate, available=True, sha256=actual, matches=actual == expected))
            if actual != expected:
                ERRORS.append(dict(binary=name, detail="actual ELF differs from freeze", path=candidate))
        if require_binaries and not any(c.get("matches", False) for c in checks):
            ERRORS.append(dict(binary=name, detail="required original ELF unavailable"))
        binary_checks.append(dict(name=name, expected_sha256=expected, observations=checks))
    comparisons = pair_rows(rows, plan)
    root_summary = check_root_summary(rows, plan)
    if root_summary.get("differences"):
        ERRORS.extend(dict(root_summary_difference=d) for d in root_summary["differences"])
    complete = len(rows) == len(jobs) and not missing and not attempted and not failures and not invalid
    presentation = check_presentation(rows, comparisons) if complete else {"status": "awaiting complete raw campaign"}
    if presentation.get("differences"):
        ERRORS.extend(dict(presentation_difference=d) for d in presentation["differences"])
    if complete:
        equal(CHECKS["latency_samples"], 91_950_000, "all latency-pass role samples")
        equal(CHECKS["histograms"], 297, "all nonempty latency roles")
        equal(CHECKS["qualified_p999_histograms"], 291, "qualified P99.9 role distributions")
        equal(CHECKS["below_100k_p999_histograms"], 6, "durable one-worker unqualified P99.9 roles")
    return dict(schema="p9-independent-numeric-v1", source_commit=frozen["source_commit"],
        plan_sha256=frozen["plan_sha256"], expected_jobs=len(jobs),
        expected_timed_public_calls=plan["expected_operations"],
        validated_complete_records=len(rows), validated_timed_public_calls=sum(r["operations"] for r in rows),
        missing_receipt_ids=missing, attempted_without_completion=attempted, observed_failures=failures,
        invalid_records=invalid, campaign_complete=complete, artifact_and_arithmetic_valid=not ERRORS,
        cpu_qualified_records=sum(r["cpu_qualified"] for r in rows),
        cpu_rejected=[dict(id=r["id"], reasons=r["cpu_issues"]) for r in rows if not r["cpu_qualified"]],
        p999_unqualified=[dict(id=r["id"], case=r["case"], backend=r["backend"], repeat=r["repeat"],
                              role=role, samples=r[role+"_latency"].get("samples"))
                          for r in rows for role in ("read", "write")
                          if r[role+"_latency"] and r[role+"_latency"].get("p999_ns") is None],
        source_checks=source_checks, binary_checks=binary_checks, receipts=receipts,
        rows=rows, comparisons=comparisons, root_summary_check=root_summary, presentation_check=presentation,
        checks=dict(CHECKS), errors=ERRORS, warnings=WARNINGS)


def markdown(result: dict) -> str:
    lines = ["# Independent P9 numerical review", "",
        f"Observed complete records: **{result['validated_complete_records']}/{result['expected_jobs']}**; "
        f"validated timed public calls: **{result['validated_timed_public_calls']:,}**; "
        f"strict CPU qualified: **{result['cpu_qualified_records']}/{result['validated_complete_records']}**.", "",
        f"Campaign complete: **{result['campaign_complete']}**. Artifact/arithmetic valid: "
        f"**{result['artifact_and_arithmetic_valid']}**. An attempted receipt is in progress or has "
        "unreported completion; it is not relabeled an observed failure.", "",
        "This independent reader executes no benchmark and imports no producer summarizer. It verifies "
        "frozen current/Git inputs, original ELFs where available, lossless raw archives, exact role counts, "
        "cumulative-bin nearest-rank quantiles, the predeclared raw CPU invariants and direct matched-repeat ratios.", "",
        "| Case | Throughput candidate/F8 | Raw CPU/op candidate/F8 | Read P99 / P99.9 | Write P99 / P99.9 |",
        "| --- | ---: | ---: | ---: | ---: |"]
    comparisons = result["comparisons"]
    def cell(case, metric, numerator="candidate", denominator="f8"):
        c = next((x for x in comparisons if x["case"] == case and x["metric"] == metric
                  and x["numerator"] == numerator and x["denominator"] == denominator), None)
        if c is None:
            return "unavailable"
        value = f"{c['observed_median']:.6g} [{c['minimum']:.6g}, {c['maximum']:.6g}]"
        if not c["complete_three"]:
            value += f" (partial n={c['observed_pair_count']})"
        if metric == "cpu_ns_op" and not c["all_cpu_qualified"]:
            value += " (raw CPU unqualified)"
        return value
    plan = json.loads((HERE / "PLAN.json").read_bytes())
    for case in plan["normal_cases"] + plan["durable_cases"]:
        name = case["name"]
        lines.append(f"| {name} | {cell(name, 'throughput')} | {cell(name, 'cpu_ns_op')} | "
                     f"{cell(name, 'read_p99_ns')} / {cell(name, 'read_p999_ns')} | "
                     f"{cell(name, 'write_p99_ns')} / {cell(name, 'write_p999_ns')} |")
    lines += ["", "## Direct comparison with the P8 reverse-release control", "",
              "These are candidate/reverse ratios measured on the same F8-based campaign. A candidate/F8 "
              "hotspot win does not replace comparison with this stronger existing control.", "",
              "| Case | Throughput | Raw CPU/op | Read P99 / P99.9 | Write P99 / P99.9 |",
              "| --- | ---: | ---: | ---: | ---: |"]
    for case in plan["normal_cases"]:
        name = case["name"]
        values = {metric: cell(name, metric, denominator="reverse") for metric in
                  ("throughput", "cpu_ns_op", "read_p99_ns", "read_p999_ns", "write_p99_ns", "write_p999_ns")}
        lines.append(f"| {name} | {values['throughput']} | {values['cpu_ns_op']} | "
                     f"{values['read_p99_ns']} / {values['read_p999_ns']} | "
                     f"{values['write_p99_ns']} / {values['write_p999_ns']} |")
    adverse = [c for c in comparisons if c["numerator"] == "candidate" and c["denominator"] == "f8"
               and c["three_repeat_adverse"] and c["metric"] in
               ("throughput", "cpu_ns_op", "read_p95_ns", "read_p99_ns", "read_p999_ns",
                "write_p95_ns", "write_p99_ns", "write_p999_ns")]
    lines += ["", "## All consistent adverse directions", "",
              "Every item below retains all three same-repeat ratios. Raw CPU observations remain visible "
              "when unqualified and cannot establish CPU improvement or adoption.", ""]
    for c in adverse:
        ratios = ", ".join(f"{p['ratio']:.8g}" for p in c["pairs"])
        suffix = " (CPU qualification failed)" if c["metric"] == "cpu_ns_op" and not c["all_cpu_qualified"] else ""
        lines.append(f"- {c['case']} / {c['metric']}: {ratios}{suffix}")
    if not adverse:
        lines.append("- No complete three-pair adverse direction is available in this snapshot; this is not evidence of universal improvement.")
    all_adverse = [c for c in comparisons if c["numerator"] == "candidate" and c["denominator"] == "f8"
                   and c["metric"] in ("throughput", "cpu_ns_op", "read_p95_ns", "read_p99_ns",
                                       "read_p999_ns", "write_p95_ns", "write_p99_ns", "write_p999_ns")
                   and any(p["ratio"] < 1 if c["metric"] == "throughput" else p["ratio"] > 1
                           for p in c["pairs"])]
    lines += ["", "## Every observed adverse primary-metric comparison", "",
              "A favorable median does not remove an adverse repeat. This table retains every candidate/F8 "
              "primary metric with at least one adverse observation; exact IDs and absolute observations are in JSON.", "",
              "| Case / metric | Repeat 0 | Repeat 1 | Repeat 2 | Adverse / observed |",
              "| --- | ---: | ---: | ---: | ---: |"]
    for c in all_adverse:
        by_repeat = {p["repeat"]: p["ratio"] for p in c["pairs"]}
        adverse_count = sum(p["ratio"] < 1 if c["metric"] == "throughput" else p["ratio"] > 1
                            for p in c["pairs"])
        values = [f"{by_repeat[i]:.8g}" if i in by_repeat else "unavailable" for i in range(3)]
        lines.append(f"| {c['case']} / {c['metric']} | " + " | ".join(values)
                     + f" | {adverse_count}/{len(c['pairs'])} |")
    lines += ["", "## Qualification and scope", "",
        "Ratios are calculated within each repeat before their median/range. No median products, pooled "
        "percentiles, timer subtraction, deleted slow runs or invented missing receipts are used. "
        "P99.9 requires 100,000 samples separately for each role. Durable one-worker P99.9 is unavailable.", "",
        "Normal phase CPU includes coordination/recording/worker-exit work; final lifetime costs are separate. "
        "Normal and durable process CPU-before probes precede wall begin, and CPU-after probes follow wall end: "
        "process CPU therefore has a wider bracket than throughput wall. Their endpoint difference is not "
        "measured; the declared CPU/wall capacity inequality remains a numerical sanity gate, not an exact "
        "same-window attribution. Worker CPU probes are enclosed by their reported worker wall intervals. "
        "Point/Keep/two-key/256-key contracts remain distinct. Durable RandomState routing varies between "
        "processes; clean reopen is not a crash/power-loss proof. These fixed-batch closed-loop results do "
        "not reproduce U's fixed-arrival experiment or certify a production SLO.", "",
        "The byte point-read/write source path is unchanged. Variation in those independent ordinary controls "
        "cannot by itself be credited to the transaction admission algorithm. Passing CPU window arithmetic "
        "does not prove physical exclusivity or remove compiler/layout/scheduler confounding.", "",
        f"Missing receipts: {result['missing_receipt_ids']}", "",
        f"Attempted without completion: {result['attempted_without_completion']}", "",
        f"Observed failures: {result['observed_failures']}", "",
        f"CPU rejected: {result['cpu_rejected']}", "",
        f"Root summary check: {result['root_summary_check']}", "",
        f"Rendered tables and CSV check: {result['presentation_check']}", "",
        f"Errors: {result['errors']}", ""]
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-prefix", default="PREFIX_NUMERIC_REVIEW")
    parser.add_argument("--final", action="store_true")
    parser.add_argument("--require-binaries", action="store_true")
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9_-]+", args.output_prefix):
        raise SystemExit("audit output prefix must be a plain filename stem")
    os.sched_setaffinity(0, {0})
    lock_path = json.loads((HERE / "PLAN.json").read_bytes())["common_lock"]
    began = time.time()
    with open(lock_path, "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        result = snapshot(args.require_binaries)
        root_complete = (result["root_summary_check"].get("status") == "matching"
                         and result["root_summary_check"].get("coverage_same_as_audit", False)
                         and result["presentation_check"].get("status") == "matching")
        result.update(audit_started_unix=began, snapshot_finished_unix=time.time(),
            snapshot_finished_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),
            audit_process_cpu_set=sorted(os.sched_getaffinity(0)), shared_lock=lock_path,
            auditor_sha256=digest(Path(__file__).read_bytes()), input_manifest_sha256=MANIFEST,
            final_requested=args.final,
            final_audit_accepted=bool(args.final and result["campaign_complete"]
                                     and result["artifact_and_arithmetic_valid"] and root_complete))
        report = markdown(result)
        (AUDIT / (args.output_prefix + ".json")).write_text(json.dumps(result, indent=2, allow_nan=False) + "\n")
        (AUDIT / (args.output_prefix + ".md")).write_text(report)
        fcntl.flock(lock, fcntl.LOCK_UN)
    print(json.dumps({k: result[k] for k in ("validated_complete_records", "expected_jobs",
        "validated_timed_public_calls", "cpu_qualified_records", "campaign_complete",
        "artifact_and_arithmetic_valid", "final_audit_accepted")}, allow_nan=False))
    return int(not result["artifact_and_arithmetic_valid"] or (args.final and not result["final_audit_accepted"]))


if __name__ == "__main__":
    raise SystemExit(main())
