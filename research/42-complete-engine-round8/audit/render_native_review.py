#!/usr/bin/env python3
"""Render every targeted condition from the independently verified receipt."""
from pathlib import Path
import json
import statistics


HERE = Path(__file__).resolve().parent
report = json.loads((HERE / "NATIVE_NUMERIC_REVIEW.json").read_text())
assert report["accepted"] and not report["smoke"]
cells = {(x["mode"], x["workload"], x["phase"], x["engine"]): x["metrics"] for x in report["summaries"]}
ratios = {(x["mode"], x["workload"], x["phase"], x["reference"], x["metric"]): x for x in report["paired_candidate_ratios"]}
engines = ["baseline", "f7", "candidate"]
works = ["read", "overwrite", "tx2", "tx-churn", "sparse-expire", "no-due-sweep"]
shapes = ["scalar", "owned64", "inline4096"]
stages = ["insert_n", "grow_n_to_2n", "replace_all_pairs", "remove_and_drop_2n", "drop_empty_store"]


def cell(values, divisor=1):
    if isinstance(values, dict):
        median, lower, upper = values["median"], values["min"], values["max"]
    else:
        median, lower, upper = statistics.median(values), min(values), max(values)
    return f"{median/divisor:,.3f} [{lower/divisor:,.3f}, {upper/divisor:,.3f}]"


def paired(values):
    if isinstance(values, dict):
        median, lower, upper, count = values["median_ratio"], values["minimum_ratio"], values["maximum_ratio"], values["candidate_lower_rounds"]
    else:
        median, lower, upper, count = statistics.median(values), min(values), max(values), sum(x < 1 for x in values)
    return f"{median:.4f} [{lower:.4f}, {upper:.4f}]; {count}/3 lower"


lines = [
    "# Native results independently recomputed",
    "",
    "All cells are **median [minimum, maximum] across all three runs**. No complete run was discarded. Ratios are computed within each declared repeat before taking their median; they are not ratios of independently selected medians.",
    "",
    "The audit accepts 135 complete observations (108 native, 27 lifecycle), 77,760,000 timed native operations, 54 exact histograms / 5,400,000 latency samples, 442,368 native objects and 110,592 lifecycle replacement transactions. The ENOSPC interruption remains: 46 original complete rows are retained byte for byte, one truncated row is archived, and only that incomplete observation was repeated. Source, original ELF and evidence hashes passed. There are 24 retained VmHWM anomalies.",
    "",
    "## Decision implications",
    "",
    "- The allocation change has a measured scalar tx2 CPU benefit versus F7 in all three repeats, but its P99.9 is worse in two repeats. Ordinary read P99.9 is worse than original Baseline in every repeat. No blanket tail-stability improvement is established.",
    "- inline4096 replacement CPU is worse than F7 in two repeats even though its separately aggregated median is lower. The complete five measured lifecycle stages are slower than Baseline in every repeat in both wall and process CPU. These adverse observations are binding; they are not removed as noise.",
    "- Wide ranges and shared-guest interruption prevent a claim of causal hardware attribution. They do not turn a regression into evidence of equivalence. The present evidence does not support promoting the candidate as a universal no-regression default.",
    "",
    "## Native throughput pass: elapsed ns per complete operation",
    "",
    "| Workload | Baseline | F7 | Candidate |",
    "|---|---:|---:|---:|",
]
for work in works:
    lines.append("| " + work + " | " + " | ".join(cell(cells[("native", work, "throughput", engine)]["ns_per_operation"]) for engine in engines) + " |")
lines += ["", "## Native throughput pass: process CPU ns per operation", "", "| Workload | Baseline | F7 | Candidate |", "|---|---:|---:|---:|"]
for work in works:
    lines.append("| " + work + " | " + " | ".join(cell(cells[("native", work, "throughput", engine)]["cpu_ns_per_operation"]) for engine in engines) + " |")
for metric, title in [("p95_ns", "P95"), ("p99_ns", "P99"), ("p999_ns", "P99.9")]:
    lines += ["", f"## Native latency pass: {title} ns", "", "Each cell describes three per-run quantiles, not a pooled percentile. Exact integer histograms include clock overhead and scheduling; no fixed-arrival queue is measured.", "", "| Workload | Baseline | F7 | Candidate |", "|---|---:|---:|---:|"]
    for work in works:
        lines.append("| " + work + " | " + " | ".join(cell(cells[("native", work, "latency", engine)][metric]) for engine in engines) + " |")
lines += ["", "## Paired native ratios: candidate / reference", "", "Lower means lower CPU cost or lower P99.9, respectively. The last number is the number of repeats where the candidate is lower; all individual ratios remain in the JSON receipt.", "", "| Workload | CPU / Baseline | CPU / F7 | P99.9 / Baseline | P99.9 / F7 |", "|---|---:|---:|---:|---:|"]
for work in works:
    columns = [ratios[("native", work, "throughput", ref, "cpu_ns_per_operation")] for ref in ["baseline", "f7"]]
    columns += [ratios[("native", work, "latency", ref, "p999_ns")] for ref in ["baseline", "f7"]]
    lines.append("| " + work + " | " + " | ".join(paired(value) for value in columns) + " |")

for metric, title in [("replace_pair_ns_per_transaction", "Replacement transaction wall ns"), ("replace_pair_cpu_ns_per_transaction", "Replacement transaction process CPU ns"), ("lifecycle_measured_elapsed_ns", "Five lifecycle stages: total measured wall ms")]:
    lines += ["", "## " + title, "", "n=4096; replacement includes construction of 8192 new native values, 4096 complete two-key transactions and synchronous Drop of all 8192 old values. Five-stage totals exclude empty-store construction, validation and memory/JSON recording.", "", "| Native shape | Baseline | F7 | Candidate |", "|---|---:|---:|---:|"]
    divisor = 1_000_000 if metric == "lifecycle_measured_elapsed_ns" else 1
    for shape in shapes:
        lines.append("| " + shape + " | " + " | ".join(cell(cells[("life", shape, "throughput", engine)][metric], divisor) for engine in engines) + " |")

total_cpu = {}
for shape in shapes:
    for engine in engines:
        metrics = cells[("life", shape, "throughput", engine)]
        total_cpu[(shape, engine)] = [sum(metrics[stage + "_cpu_ns"]["values"][rep] for stage in stages) for rep in range(3)]
lines += ["", "## Five lifecycle stages: total process CPU ms", "", "Sums are formed within each run from the five independently verified stage CPU intervals, then summarized. They are not sums of per-stage medians.", "", "| Native shape | Baseline | F7 | Candidate |", "|---|---:|---:|---:|"]
for shape in shapes:
    lines.append("| " + shape + " | " + " | ".join(cell(total_cpu[(shape, engine)], 1_000_000) for engine in engines) + " |")
lines += ["", "## Paired native lifecycle ratios", "", "| Shape | Metric | Candidate / Baseline | Candidate / F7 |", "|---|---|---:|---:|"]
for shape in shapes:
    for metric, label in [("replace_pair_cpu_ns_per_transaction", "replacement CPU"), ("lifecycle_measured_elapsed_ns", "five-stage wall")]:
        lines.append("| " + shape + " | " + label + " | " + " | ".join(paired(ratios[("life", shape, "throughput", ref, metric)]) for ref in ["baseline", "f7"]) + " |")
    columns = [[candidate / control for candidate, control in zip(total_cpu[(shape, "candidate")], total_cpu[(shape, reference)])] for reference in ["baseline", "f7"]]
    lines.append("| " + shape + " | five-stage CPU | " + " | ".join(paired(value) for value in columns) + " |")
for metric_suffix, title in [("_elapsed_ns", "Lifecycle individual stages: wall ms"), ("_cpu_ns", "Lifecycle individual stages: process CPU ms")]:
    lines += ["", "## " + title, "", "| Shape | Stage | Baseline | F7 | Candidate |", "|---|---|---:|---:|---:|"]
    for shape in shapes:
        for stage in stages:
            lines.append("| " + shape + " | " + stage + " | " + " | ".join(cell(cells[("life", shape, "throughput", engine)][stage + metric_suffix], 1_000_000) for engine in engines) + " |")
lines += ["", "## Memory and reproduction", "", "Whole-process RSS/PSS, every snapshot range, all individual repeats and paired ratios are retained in NATIVE_NUMERIC_REVIEW.json. These include traces, sample buffers, models/JSON and allocator retention; do not relabel them as precise engine-owned bytes. Native inline4096 PSS after replacement and after complete native removal remains about 53,3xx KiB for all controls, before the empty table is destroyed; the candidate has not demonstrated a material reduction of that retained capacity.", "", "Recompute without measuring:", "", "```sh", "python research/42-complete-engine-round8/audit/verify_native.py --directory research/42-complete-engine-round8/results/native --output research/42-complete-engine-round8/audit/NATIVE_NUMERIC_REVIEW.json", "python research/42-complete-engine-round8/audit/render_native_review.py", "```", ""]
(HERE / "NATIVE_RESULTS.md").write_text("\n".join(lines))
print("Wrote complete native/lifecycle tables with every condition and all ranges.")
