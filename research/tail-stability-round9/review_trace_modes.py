#!/usr/bin/env python3
"""Reproduce the U9 diagnostic-mode comparison from receipts and compact tail evidence."""
import csv
import fcntl
import gzip
import hashlib
import json
from pathlib import Path

import analyze_trace


ROOT = Path(__file__).resolve().parent
RESULTS = ROOT / "results"
COMPONENTS = analyze_trace.COMPONENTS


def table(headers, rows):
    return "\n".join(["| " + " | ".join(headers) + " |", "| " + " | ".join("---" for _ in headers) + " |",
                       *("| " + " | ".join(map(str, row)) + " |" for row in rows)])


def main():
    with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        print("joint trace review lock acquired", flush=True)
        review_locked()
    print("joint trace review lock released", flush=True)


def review_locked():
    rows, traced, receipts = [], [], {}
    condition_keys = ("engine", "work", "keys", "shards", "workers", "rate", "duration_ms", "warmup_ms",
                      "value_bytes", "hot_percent", "spin_ns", "checkpoint_ms", "maintenance_ms", "worker_cpus", "seed")
    for phase, mode in (("memory", "untraced"), ("trace", "CPU trace"), ("trace-control", "timestamp trace")):
        ledger = RESULTS / (phase + ".jsonl")
        data = ledger.read_text() if ledger.exists() else gzip.decompress(ledger.with_suffix(".jsonl.gz").read_bytes()).decode()
        for source in data.splitlines():
            receipt = json.loads(source)
            measurement = receipt["measurement"]
            config = measurement["config"]
            if config["engine"] not in ("noop", "nazo", "kevy"):
                continue
            key = (config["engine"], receipt["plan_row"]["repeat"])
            common = {name: config[name] for name in condition_keys}
            if key in receipts:
                if common != receipts[key]["condition"] or receipt["binary_sha256_before"] != receipts[key]["elf"]:
                    raise ValueError("instrumentation modes differ in workload condition or frozen ELF")
            else:
                receipts[key] = {"condition": common, "elf": receipt["binary_sha256_before"]}
            metric = measurement["metrics"]
            row = {"run_id": receipt["run_id"], "engine": config["engine"], "repeat": receipt["plan_row"]["repeat"],
                   "mode": mode, "status": receipt["status"], "semantic_checks_pass": measurement["semantic_checks_pass"],
                   "measured_api_calls": measurement["expected_offered"],
                   "response_p99_ns": metric["arrival_to_finish"]["p99_ns"],
                   "response_p999_ns": metric["arrival_to_finish"]["p999_observed_ns"],
                   "service_p99_ns": metric["start_to_finish"]["p99_ns"],
                   "cohort_cpu_ns_per_call": measurement["cohort_native_cpu_ns_per_completed"],
                   "raw_process_cpu_qualified": measurement["cpu_accounting_qualified"],
                   "warmup_backlog_ns": measurement["warmup_backlog_ns"],
                   "throughput_with_drain": measurement["completed_ops_per_second_including_drain"],
                   "elf_sha256": receipt["binary_sha256_before"],
                   "performance_eligible": mode == "untraced"}
            if mode != "untraced":
                path = RESULTS / "trace-analysis" / receipt["run_id"]
                analysis = json.loads((path / "analysis.json").read_text())
                verified = analyze_trace.verify_retained_tail(path)
                summary = analysis["summary"]
                for name in COMPONENTS:
                    row[f"response_p99_tail_share_{name}"] = summary[f"response_p99_tail_share_{name}"]
                row.update(exact_response_p99_ns=summary["response_p99_ns"],
                           exact_response_p999_ns=summary["response_p999_observed_ns"],
                           api_service_max_ns=summary["service_max_ns"],
                           api_offcpu_lower_max_ns=summary.get("api_offcpu_lower_max_ns"),
                           api_offcpu_lower_mean_ns=summary.get("api_offcpu_lower_mean_ns"),
                           retained_records=verified["retained_records"],
                           selected_tail_records=verified["selected_requests"],
                           retained_gzip_bytes=analysis["complete_p99_tail_retention"]["retained_gzip_bytes"])
                traced.append((row, analysis))
            rows.append(row)
    if len(traced) != 15 or len(rows) != 24:
        raise ValueError("expected all 15 diagnostic and nine native/noop untraced comparison rows")
    if any(row["status"] != "ok" or not row["semantic_checks_pass"] for row in rows):
        raise ValueError("a complete comparison row failed; do not silently exclude it")
    total_source = sum(analysis["summary"]["total_trace_records"] for _, analysis in traced)
    total_measured = sum(analysis["summary"]["measured_api_calls"] for _, analysis in traced)
    if total_source != 2_475_000 or total_measured != 2_250_000:
        raise ValueError("joint trace population changed")
    ratios = []
    for engine in ("noop", "nazo"):
        for repeat in range(3):
            group = {row["mode"]: row for row in rows if row["engine"] == engine and row["repeat"] == repeat}
            ratios.append({"engine": engine, "repeat": repeat,
                           "cpu_trace_over_timestamp_cohort_cpu_ratio": group["CPU trace"]["cohort_cpu_ns_per_call"] / group["timestamp trace"]["cohort_cpu_ns_per_call"],
                           "cpu_trace_over_timestamp_response_p99_ratio": group["CPU trace"]["response_p99_ns"] / group["timestamp trace"]["response_p99_ns"],
                           "interpretation": "Separate temporal cohorts; descriptive instrumentation comparison, not isolated probe cost or engine improvement"})
    # The timestamp-only Nazo r1's worst request and two successors expose a
    # concrete wait-return event followed by inherited FIFO delay.
    example_dir = RESULTS / "trace-analysis" / "u9-trace-control-nazo-r1"
    example_analysis = json.loads((example_dir / "analysis.json").read_text())
    first = example_analysis["worst_events"][0]["job"]
    wanted = {first - 4, first, first + 4, first + 8}
    with gzip.open(example_dir / "response-p99-tail.csv.gz", "rt") as source:
        witnesses = []
        for source_row in csv.DictReader(source):
            row = {key: int(value) if value else None for key, value in source_row.items()}
            if row["job"] in wanted:
                witnesses.append({**row, **analyze_trace.components(row)})
    if {row["job"] for row in witnesses} != wanted:
        raise ValueError("requested causal timeline witnesses are absent")
    evidence = {"schema": "nazo-tail-joint-instrumentation-review-v1", "full_trace_runs_audited": 15,
                "total_trace_records": total_source, "measured_trace_requests": total_measured,
                "warmup_trace_requests": total_source-total_measured,
                "complete_p99_tail_records": sum(row["selected_tail_records"] for row, _ in traced),
                "retained_records_including_predecessors": sum(row["retained_records"] for row, _ in traced),
                "retained_gzip_bytes": sum(row["retained_gzip_bytes"] for row, _ in traced),
                "all_plan_conditions_and_elves_match_across_modes": True,
                "rows": rows, "ratios": ratios, "timestamp_only_timeline": witnesses,
                "old_U8_extremes_attributed": False, "optimization_claim": False}
    output = RESULTS / "trace-joint-review"
    output.mkdir(exist_ok=True)
    analyze_trace.write_csv(output / "runs.csv", rows)
    analyze_trace.write_csv(output / "mode-ratios.csv", ratios)
    (output / "review.json").write_text(json.dumps(evidence, indent=2) + "\n")

    lines = ["# Independent U9 joint trace audit", "",
             "All 15 complete diagnostic traces passed schedule, identity, count, previous-finish linkage and exact per-request decomposition checks. The audit covers **2,475,000 rows: 2,250,000 measured calls and 225,000 warmup calls**. No failed or unfavorable performance row was dropped.", "",
             "The nine CPU-trace runs and six timestamp-only controls have matching workload conditions and the same frozen parent ELF as their untraced native/noop counterparts. These are separate temporal cohorts, not simultaneous paired measurements.", "",
             "## All mode results", "",
             "Response values below are receipt HDR values. Exact trace ranks are separately preserved. CPU is the calling-thread cohort measure; raw-process qualification flags and warmup backlog remain in runs.csv.", "",
             table(["Engine", "Mode", "Repeat", "Response P99 (ms)", "P99.9 (ms)", "API P99 (us)", "Cohort CPU (us/call)"],
                   [[r["engine"], r["mode"], r["repeat"], f'{r["response_p99_ns"]/1e6:.6f}', f'{r["response_p999_ns"]/1e6:.6f}', f'{r["service_p99_ns"]/1e3:.3f}', f'{r["cohort_cpu_ns_per_call"]/1e3:.3f}'] for r in rows]), "",
             "The original U8 0.372–44.204 ms P99 range did not recur in the new untraced Nazo cohort. This is a new F8/time/environment cohort and cannot establish the cause of those old outliers. Current untraced P99.9 still varies and does not establish stable dominance over Kevy.", "",
             "## Joint contributions within each run's P99 response tail", "",
             "Each percentage is the sum of that component divided by the sum of response times over the SAME requests whose response is at least the exact P99, including ties. The five columns sum to 100%. These are neither differences of percentiles nor mutually independent causal effects. Inherited backlog is a propagated consequence.", "",
             table(["Run", "Inherited FIFO", "Before wait", "Wait return", "Admission", "API service"],
                   [[r["run_id"], *(f'{100*r["response_p99_tail_share_"+name]:.3f}%' for name in COMPONENTS)] for r, _ in traced]), "",
             "For both Nazo trace modes, most slow-request latency is inherited FIFO delay, followed by new wait-return lateness. The timestamp-only control preserves this pattern without thread-CPU probes. Noop also exhibits long wait-return events, so engine work is unnecessary for those observed events. This does not make every non-executing interval a scheduler-only event or prove an explanation for U8.", "",
             "## Concrete timestamp-only timeline", "",
             "Nazo timestamp-only r1, one lane; all values in microseconds. The predecessor is retained even if it is outside the selected tail. The first late call has no inherited backlog: it becomes late while in the pacer. Subsequent requests inherit its completion delay. Ordinary mixed20 invokes no transaction, checkpoint, maintenance or WAL.", "",
             table(["Job", "Worker", "Arrival", "Before wait", "Wait return", "API start", "API finish", "Inherited", "New wait delay", "Service"],
                   [[r["job"], r["worker"], *(f'{r[k]/1e3:.3f}' for k in ("arrival_ns", "before_wait_ns", "after_wait_ns", "api_start_ns", "api_end_ns", "inherited_backlog_ns", "wait_return_added_ns", "service_ns"))] for r in witnesses]), "",
             "## CPU probes and non-executing API bounds", "",
             table(["Run", "Max API wall (us)", "Max lower bound on non-executing API time (us)"],
                   [[r["run_id"], f'{r["api_service_max_ns"]/1e3:.3f}', f'{r["api_offcpu_lower_max_ns"]/1e3:.3f}'] for r, _ in traced if r["mode"] == "CPU trace"]), "",
             "The maximum API wall time and maximum lower bound may come from different requests. The bound subtracts the enclosing CPU-clock delta conservatively and includes bracket-width and resolution uncertainty; individual source rows retain the joint values. A zero lower bound does not establish zero descheduling. Non-executing time can include locks, I/O or scheduling and is not a cache-coherence measurement.", "",
             table(["Engine", "Repeat", "CPU trace / timestamp CPU", "CPU trace / timestamp response P99"],
                   [[r["engine"], r["repeat"], f'{r["cpu_trace_over_timestamp_cohort_cpu_ratio"]:.4f}', f'{r["cpu_trace_over_timestamp_response_p99_ratio"]:.4f}'] for r in ratios]), "",
             "CPU tracing adds real work and the observed CPU ratios are greater than one in these six comparisons. Response-tail ratios move in both directions. Time-varying host conditions remain a confounder; no isolated probe-cost estimate or engine speedup follows. Neither traced mode qualifies a performance improvement.", "",
             "## Compact reproducible evidence", "",
             f'Every exact P99-tail request is retained: **{evidence["complete_p99_tail_records"]:,} selected records**, **{evidence["retained_records_including_predecessors"]:,} with immediate predecessors**, {evidence["retained_gzip_bytes"]:,} compressed bytes across 15 deterministic gzip files. Manifests bind each original full CSV SHA, exact threshold, omitted count/max, retained hashes and whole-run population.', "",
             "`analyze_trace.py --verify-tail <run-directory>` independently recomputes tail attribution and response P99/P99.9 from compact evidence. Full-population P95 and component distributions require the original full CSV; excluded-count/max completeness is a full-audit assertion and cannot be proved from the retained subset. Retained evidence does not convert a diagnostic run into performance evidence.", "",
             "No production change is justified by these memory-only traces. Checkpoint I/O exclusion and transaction coordination remain separately controlled questions.", ""]
    (ROOT / "TRACE_JOINT_REVIEW.md").write_text("\n".join(lines))
    print(json.dumps({key: evidence[key] for key in ("full_trace_runs_audited", "total_trace_records", "measured_trace_requests", "complete_p99_tail_records", "retained_records_including_predecessors", "retained_gzip_bytes")}))


if __name__ == "__main__":
    main()
