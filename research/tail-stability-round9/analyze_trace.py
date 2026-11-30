#!/usr/bin/env python3
"""Audit a complete diagnostic trace; retain additive causes, not percentile differences."""
import argparse
from array import array
import csv
import hashlib
import heapq
import json
import math
from pathlib import Path


COMPONENTS = (
    "inherited_backlog_ns", "pre_wait_added_ns", "wait_return_added_ns",
    "admission_ns", "service_ns",
)
VALUES = ("response_ns", "queue_ns", *COMPONENTS)
CPU_VALUES = ("api_cpu_delta_ns", "api_offcpu_lower_ns", "api_offcpu_upper_ns")


def digest(path):
    value = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1 << 20), b""):
            value.update(block)
    return value.hexdigest()


def components(row, resolution=0):
    """Partition THIS request. CPU bounds include clock bracketing uncertainty."""
    a, b, w, s, f = (row[name] for name in (
        "arrival_ns", "before_wait_ns", "after_wait_ns", "api_start_ns", "api_end_ns"))
    p = row["previous_finish_ns"] if row["has_previous"] else a
    if not (b <= w <= s <= f and a <= w):
        raise ValueError("nonmonotonic operation timestamps")
    if row["has_previous"] and p > b:
        raise ValueError("previous completion occurs after next before_wait")
    result = {
        "inherited_backlog_ns": max(p - a, 0),
        "pre_wait_added_ns": max(b - max(a, p), 0),
        "wait_return_added_ns": max(w - max(a, b), 0),
        "admission_ns": s - w,
        "service_ns": f - s,
        "queue_ns": s - a,
        "response_ns": f - a,
    }
    if sum(result[name] for name in COMPONENTS) != result["response_ns"]:
        raise ValueError("per-request latency partition does not sum exactly")
    if row.get("cpu_before_api_ns") is not None:
        delta = row["cpu_after_api_ns"] - row["cpu_before_api_ns"]
        if delta < 0:
            raise ValueError("thread CPU clock moved backwards")
        start, end = row["cpu_before_api_wall_start_ns"], row["cpu_after_api_wall_end_ns"]
        if not (start <= row["cpu_before_api_wall_end_ns"] <= s <= f
                <= row["cpu_after_api_wall_start_ns"] <= end):
            raise ValueError("CPU sample brackets do not enclose the API interval")
        extra_wall = s - start + end - f
        error = 2 * resolution
        # CPU delta covers the API AND surrounding clock/probe work. Counting
        # all delta as API CPU gives a lower bound on non-executing API time.
        lower = max(0, f - s - delta - error)
        upper = f - s - max(0, delta - extra_wall - error)
        if upper < lower or upper > f - s:
            raise ValueError("CPU clock delta is inconsistent with wall-clock bounds")
        result.update(api_cpu_delta_ns=delta, api_offcpu_lower_ns=lower,
                      api_offcpu_upper_ns=upper,
                      api_cpu_bracket_extra_wall_ns=extra_wall)
    return result


def stats(values):
    if not values:
        return {"samples": 0}
    ordered = sorted(values)
    n = len(ordered)
    quantile = lambda q: ordered[max(0, math.ceil(n * q) - 1)]
    return {"samples": n, "mean_ns": sum(ordered) / n,
            "p95_ns": quantile(.95), "p99_ns": quantile(.99),
            "p999_observed_ns": quantile(.999),
            "p999_ns": quantile(.999) if n >= 100_000 else None,
            "max_ns": ordered[-1]}


def flat_stats(prefix, values):
    return {f"{prefix}_{name}": value for name, value in stats(values).items()}


def receipt(path, trace):
    text = path.read_text()
    try:
        records = json.loads(text)
        records = records if isinstance(records, list) else [records]
    except json.JSONDecodeError:
        records = [json.loads(line) for line in text.splitlines() if line.strip()]
    exact, matching_names = [], []
    for record in records:
        measurement = record.get("measurement", record)
        metadata = measurement.get("trace")
        if metadata:
            path = Path(metadata["path"])
            if path.resolve() == trace.resolve():
                exact.append((record, measurement))
            if path.name == trace.name:
                matching_names.append((record, measurement))
    matches = exact or matching_names
    if len(matches) != 1:
        raise ValueError(f"expected one receipt for {trace.name}, found {len(matches)}")
    return matches[0]


def write_csv(path, rows):
    if not rows:
        path.write_text("")
        return
    names = list(dict.fromkeys(name for row in rows for name in row))
    with path.open("w", newline="") as output:
        writer = csv.DictWriter(output, fieldnames=names)
        writer.writeheader()
        writer.writerows(rows)


def audit(trace, receipt_path, output, keep_events, threshold_ns):
    outer, measurement = receipt(receipt_path, trace)
    config, metadata = measurement["config"], measurement["trace"]
    worker_count, rate = config["workers"], config["rate"]
    warmup_ns = config["warmup_ms"] * 1_000_000
    expected_total = measurement["expected_offered"] + measurement["expected_warmup_offered"]
    resolution = metadata.get("cpu_clock_resolution_ns") or 0
    if metadata["cpu_probe_enabled"] and not resolution:
        raise ValueError("CPU traces require advertised CPU-clock resolution in receipt")
    values = {name: array("q") for name in VALUES + CPU_VALUES}
    windows, workers, calls = {}, {}, {}
    previous, seen, tops = {}, set(), {}
    count = measured_count = write_count = logical_keys = 0
    rank_names = ("response_ns", "service_ns", "pre_wait_added_ns", "wait_return_added_ns",
                  "api_offcpu_lower_ns")
    with trace.open(newline="") as source:
        for line_number, source_row in enumerate(csv.DictReader(source), 2):
            if None in source_row:
                raise ValueError(f"unexpected columns on CSV line {line_number}")
            row = {key: int(value) if value else None for key, value in source_row.items()}
            job, worker = row["job"], row["worker"]
            if job in seen or worker != job % worker_count or not 0 <= job < expected_total:
                raise ValueError(f"duplicate, wrong-worker or out-of-range job on line {line_number}")
            seen.add(job)
            if row["arrival_ns"] != job * 1_000_000_000 // rate:
                raise ValueError("arrival schedule changed")
            if bool(row["measured"]) != (row["arrival_ns"] >= warmup_ns):
                raise ValueError("warmup/measurement cohort changed")
            if bool(row["has_previous"]) != (worker in previous):
                raise ValueError("previous-operation linkage missing or invented")
            if worker in previous:
                before = previous[worker]
                if job != before["job"] + worker_count or row["previous_finish_ns"] != before["api_end_ns"]:
                    raise ValueError("worker sequence or previous-completion linkage changed")
            previous[worker] = row
            pair = config["work"] == "tx20" and bool(row["write"])
            if row["logical_keys"] != (2 if pair else 1):
                raise ValueError("logical-key count mismatches operation contract")
            if pair and row["second_key_index"] != (row["key_index"] + 1) % config["keys"]:
                raise ValueError("transaction second key mismatches documented neighbor mapping")
            result = components(row, resolution)
            if bool(result.get("api_cpu_delta_ns") is not None) != bool(metadata["cpu_probe_enabled"]):
                raise ValueError("trace CPU columns disagree with receipt")
            count += 1
            if not row["measured"]:
                continue
            measured_count += 1
            write_count += row["write"]
            logical_keys += row["logical_keys"]
            for name in values:
                if name in result:
                    values[name].append(result[name])
            window = (row["arrival_ns"] - warmup_ns) // 1_000_000_000
            for group in (windows.setdefault((-1, window), {}),
                          windows.setdefault((worker, window), {}),
                          workers.setdefault(worker, {}),
                          calls.setdefault("write" if row["write"] else "read", {})):
                for name in ("response_ns", "queue_ns", "service_ns"):
                    group.setdefault(name, array("q")).append(result[name])
            for name in rank_names:
                score = result.get(name, 0)
                heap = tops.setdefault(name, [])
                if score > 0 and (len(heap) < keep_events or score > heap[0][0]):
                    item = (score, job, {**row, **result})
                    if len(heap) < keep_events:
                        heapq.heappush(heap, item)
                    else:
                        heapq.heapreplace(heap, item)
    if count != expected_total or count != metadata["records"] or measured_count != measurement["expected_offered"]:
        raise ValueError("trace does not cover every offered warmup and measurement request")
    if write_count != measurement["metrics"]["writes"] or logical_keys != measurement["logical_keys_accessed"]:
        raise ValueError("trace operation counts disagree with receipt")

    summary = {"run_id": outer.get("run_id", trace.stem), "engine": config["engine"],
               "work": config["work"], "rate": rate, "worker_cpus": str(config["worker_cpus"]),
               "performance_eligible": False, "semantic_checks_pass": measurement["semantic_checks_pass"],
               "trace_sha256": digest(trace), "receipt_sha256": digest(receipt_path),
               "total_trace_records": count, "measured_api_calls": measured_count,
               "write_api_calls": write_count, "logical_keys_accessed": logical_keys,
               "cpu_probe_enabled": metadata["cpu_probe_enabled"], "cpu_clock_resolution_ns": resolution}
    for name, data in values.items():
        summary.update(flat_stats(name.removesuffix("_ns"), data))
    p99 = stats(values["response_ns"])["p99_ns"]
    tail = [i for i, value in enumerate(values["response_ns"]) if value >= p99]
    tail_total = sum(values["response_ns"][i] for i in tail)
    summary["response_p99_tail_samples_including_ties"] = len(tail)
    for name in COMPONENTS:
        total = sum(values[name][i] for i in tail)
        summary[f"response_p99_tail_mean_{name}"] = total / len(tail)
        summary[f"response_p99_tail_share_{name}"] = total / tail_total if tail_total else 0

    window_rows = []
    for (worker, window), group in sorted(windows.items()):
        item = {"worker": worker, "scheduled_second": window,
                "outlier_threshold_ns": threshold_ns}
        for name, data in group.items():
            item.update(flat_stats(name.removesuffix("_ns"), data))
        item["outlier_p99"] = item["response_p99_ns"] >= threshold_ns
        window_rows.append(item)
    worker_rows = []
    for worker, group in sorted(workers.items()):
        item = {"worker": worker,
                "configured_cpu": config["worker_cpus"][worker] if config["worker_cpus"] else None}
        for name, data in group.items():
            item.update(flat_stats(name.removesuffix("_ns"), data))
        item.update({f"usage_{key}": value for key, value in measurement["worker_usage"][worker].items()})
        worker_rows.append(item)
    events = {}
    for category, heap in tops.items():
        for _, job, event in sorted(heap, reverse=True):
            if job not in events:
                events[job] = {"ranked_for": [], **event}
            events[job]["ranked_for"].append(category)
    details = {
        "schema": "nazo-tail-additive-trace-audit-v1", "summary": summary,
        "audit": {"all_offered_ids_once": True, "exact_arrivals": True,
                  "per_worker_previous_finish_linkage": True, "exact_per_request_partition": True},
        "components": {
            "inherited_backlog_ns": "max(previous API finish - current arrival, 0); inherited FIFO lateness, not an independent root cause",
            "pre_wait_added_ns": "new lateness before entering wait; includes prior bookkeeping, generator work, tracing, allocation/descheduling outside API",
            "wait_return_added_ns": "lateness added while in pacing wait; includes syscall execution and timer/scheduling delay; not exclusively scheduler time",
            "admission_ns": "after wait to API start; includes first-cohort usage and optional CPU probe",
            "service_ns": "complete API wall interval; contains running, lock/I/O waits and descheduling",
        },
        "conditional_tail": "Exact additive component means/shares over requests whose response >= this run's exact nearest-rank P99; ties retained. No subtraction of different quantiles.",
        "cpu_bounds": "Bounds apply to non-executing time INSIDE the API wall interval. Thread CPU samples also include boundary probes; maximum boundary wall time and twice advertised CPU clock resolution bound this uncertainty. Non-executing includes locks, I/O and descheduling; these are not separately attributed.",
        "limitations": ["Diagnostic instrumentation changes execution and memory; never promote these tails as an engine speedup.",
                        "Advertised CPU clock resolution is not an independent clock-accuracy or host-exclusivity certificate.",
                        "No perf/lock-event evidence is inferred from wall/CPU subtraction.",
                        "Quantiles are exact nearest-rank here; benchmark receipt uses HDR 3 significant digits.",
                        "All windows are retained; threshold only labels them. Raw trace SHA binds the input; selected worst events are not the complete trace."],
        "call_types": {kind: {name: stats(data) for name, data in group.items()} for kind, group in calls.items()},
        "worst_events": sorted(events.values(), key=lambda event: event["response_ns"], reverse=True),
    }
    output.mkdir(parents=True, exist_ok=True)
    write_csv(output / "summary.csv", [summary])
    write_csv(output / "windows.csv", window_rows)
    write_csv(output / "workers.csv", worker_rows)
    (output / "analysis.json").write_text(json.dumps(details, indent=2) + "\n")
    return {"output": str(output), "records_audited": count,
            "measured_api_calls": measured_count, "worst_events_retained": len(events),
            "response_p99_ns": p99, "cpu_probe_enabled": metadata["cpu_probe_enabled"]}


def self_test():
    first = dict(arrival_ns=100, before_wait_ns=20, after_wait_ns=110,
                 api_start_ns=115, api_end_ns=125, previous_finish_ns=0, has_previous=0)
    assert components(first)["response_ns"] == 25
    assert [components(first)[key] for key in COMPONENTS] == [0, 0, 10, 5, 10]
    queued = dict(arrival_ns=200, before_wait_ns=270, after_wait_ns=280,
                  api_start_ns=285, api_end_ns=300, previous_finish_ns=250, has_previous=1)
    assert [components(queued)[key] for key in COMPONENTS] == [50, 20, 10, 5, 15]
    queued.update(cpu_before_api_ns=1000, cpu_after_api_ns=1005,
                  cpu_before_api_wall_start_ns=282, cpu_before_api_wall_end_ns=284,
                  cpu_after_api_wall_start_ns=301, cpu_after_api_wall_end_ns=303)
    bounds = components(queued, 1)
    assert bounds["api_offcpu_lower_ns"] == 8
    assert bounds["api_offcpu_upper_ns"] == 15
    assert stats(array("q", range(1, 101)))["p99_ns"] == 99
    assert stats(array("q", range(1, 101)))["p999_ns"] is None
    print("exact decomposition, warmup first row, bracketed CPU bounds and rank checks passed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path, nargs="?")
    parser.add_argument("--receipt", type=Path)
    parser.add_argument("--output-dir", type=Path)
    parser.add_argument("--keep-events", type=int, default=8, help="worst events per component; deduplicated")
    parser.add_argument("--outlier-threshold-ns", type=int, default=1_000_000)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    if not args.trace or not args.receipt or not args.output_dir or args.keep_events < 1:
        parser.error("trace, --receipt, --output-dir and positive --keep-events are required")
    print(json.dumps(audit(args.trace, args.receipt, args.output_dir,
                           args.keep_events, args.outlier_threshold_ns)))


if __name__ == "__main__":
    main()
