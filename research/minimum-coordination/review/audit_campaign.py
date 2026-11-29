#!/usr/bin/env python3
"""Independent arithmetic/source audit; never imports runner or runs benchmarks.

The XZ archive contains the canonical original stdout bytes. Local gzip copies
are additionally checked when present; their compressed representation is not
part of the numerical contract. The local ELF is checked when available.
"""
import argparse
from collections import Counter, defaultdict
from datetime import datetime, timezone
import gzip
import hashlib
import json
import lzma
import math
from pathlib import Path
import random
import subprocess


RESEARCH = Path(__file__).resolve().parents[1]
REPO = RESEARCH.parents[1]
MASK = (1 << 64) - 1
COUNTERS = Counter()


def check(test, category, detail):
    COUNTERS[category] += 1
    if not test:
        raise AssertionError(f"{category}: {detail}")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read_json(path):
    return json.loads(path.read_text())


def git_bytes(*args):
    return subprocess.check_output(["git", *args], cwd=REPO)


def triple(values):
    ordered = sorted(values)
    n = len(ordered)
    median = ordered[n // 2] if n % 2 else (ordered[n // 2 - 1] + ordered[n // 2]) / 2
    return {"min": ordered[0], "median": median, "max": ordered[-1]}


def distribution(hist, expected, tag):
    check(set(hist) == {"samples", "p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns", "histogram"},
          "histogram_schema", tag)
    check(type(hist["samples"]) is int and hist["samples"] == expected,
          "sample_count", tag)
    bins = hist["histogram"]
    check(isinstance(bins, list), "histogram_schema", tag)
    last = -1
    cumulative = 0
    total_ns = 0
    for item in bins:
        check(isinstance(item, list) and len(item) == 2, "histogram_bin", tag)
        ns, count = item
        check(type(ns) is int and ns > last and type(count) is int and count > 0,
              "histogram_bin", tag)
        last = ns
        cumulative += count
        total_ns += ns * count
    check(cumulative == expected, "histogram_count", tag)
    ratios = {"p50_ns": (1, 2), "p95_ns": (95, 100), "p99_ns": (99, 100),
              "p999_ns": (999, 1000), "max_ns": (1, 1)}
    result = {"samples": expected}
    for name, (num, den) in ratios.items():
        wanted = None
        if expected:
            # Source contract: zero-based order statistic floor((n - 1) * q).
            # Locate it directly in the retained run-length counts.
            rank = ((expected - 1) * num) // den + 1
            seen = 0
            for ns, count in bins:
                seen += count
                if seen >= rank:
                    wanted = ns
                    break
        check(hist[name] == wanted, "histogram_rank", f"{tag}/{name}")
        result[name] = wanted
    return result, total_ns, len(bins)


def reconstruct_checksums(case, operations):
    """Only cases with deterministic per-worker values; no concurrent oracle fiction."""
    if case["read_percent"] == 100:
        factor = 2 if case["operation"] == "pair" else 1
        return [factor * operations] * case["threads"]
    if case["threads"] != 1 and case["operation"] != "churn":
        return None
    answers = []
    for thread in range(case["threads"]):
        versions = [0] * case["keys"]
        checksum = 0
        for op in range(operations):
            pair = case["operation"] == "pair"
            if case["operation"] == "churn":
                index = thread * (case["keys"] // 16)
            elif case["pattern"] == "hot":
                index = 0
            else:
                choices = case["keys"] // (2 if pair else 1)
                index = (104729 * op + op // 100 + 17 * thread) & (choices - 1)
            if pair:
                per_shard = case["keys"] // 16
                index = 2 * (index // per_shard) * per_shard + index % per_shard
            version = versions[index]
            if (37 * op + 17 * thread) % 100 < case["read_percent"]:
                value = (version + ((version & 255) | 1)) * (2 if pair else 1)
            else:
                version += 1
                versions[index] = version
                if pair:
                    versions[index + case["keys"] // 16] = version
                value = version
            checksum = (checksum + value) & MASK
        answers.append(checksum)
    return answers


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--campaign", type=Path, default=RESEARCH / "results/campaign")
    parser.add_argument("--output", type=Path, default=Path(__file__).with_name("CAMPAIGN_AUDIT.json"))
    parser.add_argument("--binary", type=Path, default=RESEARCH / "harness/target/release/bench-coordination")
    parser.add_argument("--require-binary", action="store_true")
    args = parser.parse_args()
    base = args.campaign.resolve()
    receipt = read_json(base / "receipt.json")
    admission = read_json(RESEARCH / "harness/ADMISSION.json")
    plan = read_json(RESEARCH / "PLAN.json")
    records = [json.loads(line) for line in (base / "runs.jsonl").read_text().splitlines()]
    schedule = read_json(base / "schedule.json")
    summaries = read_json(base / "summary.json")
    packing = read_json(base / "PACKING.json")
    cases = {case["name"]: case for case in plan["conditions"]}
    expected_processes = plan["repeats"] * 2 * sum(len(c["backends"]) for c in cases.values())
    check(receipt["plan"] == plan, "plan", "receipt versus PLAN.json")
    check(len(cases) == len(plan["conditions"]), "plan", "unique conditions")
    check(len(records) == len(schedule) == expected_processes == 390,
          "coverage", "complete finite campaign")
    for flag in ("complete", "sources_unchanged", "binary_unchanged"):
        check(receipt[flag] is True, "receipt", flag)
    check(receipt["failures"] == 0 and receipt["processes_completed"] == expected_processes
          and receipt["processes_expected"] == expected_processes, "receipt", "process counts")
    check(0 < receipt["elapsed_seconds"] <= plan["budget_seconds"], "receipt", "campaign budget")

    commit = receipt["source_commit"]
    tree = git_bytes("rev-parse", f"{commit}^{{tree}}").decode().strip()
    check(tree == receipt["source_tree"], "source_binding", "git tree")
    paths = {REPO / "Cargo.toml", REPO / "Cargo.lock", RESEARCH / "PLAN.json",
             RESEARCH / "scripts/run_campaign.py"}
    paths.update((REPO / "src").rglob("*.rs"))
    for folder in (RESEARCH / "harness", RESEARCH / "controls", REPO / "research/local-frontier/inline-prototype"):
        paths.update((folder / "Cargo.toml", folder / "Cargo.lock"))
        paths.update((folder / "src").rglob("*.rs"))
    check({str(p.relative_to(REPO)) for p in paths} == set(receipt["sources"]),
          "source_binding", "complete compiled-source/plan/runner inventory")
    for rel, sha in receipt["sources"].items():
        check(digest((REPO / rel).read_bytes()) == sha, "source_binding", f"working {rel}")
        check(digest(git_bytes("show", f"{commit}:{rel}")) == sha,
              "source_binding", f"committed {rel}")
    check(admission["passed"] is True, "admission", "passed")
    for rel, sha in admission["source_sha256"].items():
        check(digest((REPO / rel).read_bytes()) == sha, "admission", f"working {rel}")
        check(digest(git_bytes("show", f"{commit}:{rel}")) == sha, "admission", f"committed {rel}")
    compiled = {p for p in receipt["sources"] if p.endswith(".rs") or p.endswith("Cargo.toml")}
    check(compiled <= set(admission["source_sha256"]), "admission", "all compiled sources covered")
    check(all(receipt["sources"][p] == admission["source_sha256"][p] for p in compiled),
          "admission", "compiled-source hashes agree")
    check(receipt["binary_sha256"] == admission["binary_sha256"], "elf_binding", "admitted hash")
    binary_checked = args.binary.exists()
    check(binary_checked or not args.require_binary, "elf_binding", "required local executable")
    if binary_checked:
        check(digest(args.binary.read_bytes()) == receipt["binary_sha256"], "elf_binding", "actual ELF bytes")
        comment = subprocess.check_output(["readelf", "-p", ".comment", str(args.binary)], text=True)
        check("rustc version 1.100.0 (0ef1bc386" in comment, "elf_binding", "ELF compiler identity")
    check(receipt["rustc"].startswith("rustc 1.100.0 (0ef1bc386"), "elf_binding", "recorded compiler")

    # Independently reproduce the documented schedule recipe, without the runner.
    rng = random.Random(plan["seed"])
    expected_schedule = []
    for repetition in range(plan["repeats"]):
        shuffled = list(plan["conditions"])
        rng.shuffle(shuffled)
        for position, case in enumerate(shuffled):
            names = case["backends"]
            offset = repetition * len(names) // plan["repeats"]
            rotated = names[offset:] + names[:offset]
            first = "throughput" if (position + repetition) % 2 == 0 else "latency"
            for which, order in ((first, rotated),
                                 ("latency" if first == "throughput" else "throughput", rotated[::-1])):
                expected_schedule.extend({"repeat": repetition, "condition": case["name"],
                                          "pass": which, "backend": name} for name in order)
    check(schedule == expected_schedule, "schedule", "seed, rotations, alternating pass order")
    archive = base / packing["archive"]
    check(digest(archive.read_bytes()) == packing["archive_sha256"], "archive", "compressed hash")
    check(archive.stat().st_size == packing["archive_bytes"], "archive", "compressed size")
    original = lzma.decompress(archive.read_bytes()).splitlines(keepends=True)
    check(len(original) == packing["stdout_count"] == len(records), "archive", "record count")
    check(sum(map(len, original)) == packing["exact_uncompressed_stdout_bytes"], "archive", "original bytes")

    groups = defaultdict(list)
    observations = []
    checksum_cache = {}
    manifest = []
    histogram_bins = 0
    latency_samples = 0
    nonempty_histograms = 0
    gzip_verified = 0
    quantization_error = Counter()
    raw_fields = {"backend", "operation", "pattern", "threads", "operations_per_thread", "read_percent",
                  "payload_bytes", "pass", "keys", "shards", "completed_reads", "completed_writes",
                  "setup_ns", "prepare_ns", "phase_ns", "phase_cpu_ns", "validation_ns", "drop_ns",
                  "lifecycle_ns", "lifecycle_cpu_ns", "full_lifecycle_ns", "full_lifecycle_cpu_ns",
                  "ops_per_s", "lifecycle_ops_per_s", "phase_cpu_ns_per_op", "coordinator_pin_ok",
                  "memory_before", "memory_ready", "memory_after_drop", "workers", "read_latency",
                  "write_latency", "correct"}
    time_fields = ("setup_ns", "prepare_ns", "phase_ns", "phase_cpu_ns", "validation_ns", "drop_ns",
                   "lifecycle_ns", "lifecycle_cpu_ns", "full_lifecycle_ns", "full_lifecycle_cpu_ns")
    for number, (record, spec, stdout) in enumerate(zip(records, schedule, original)):
        tag = f"run {number}"
        check(record["number"] == number and all(record[k] == v for k, v in spec.items()), "run_identity", tag)
        check(record["stdout"] == f"raw/{number:04}.json.gz", "run_identity", tag)
        check(record["status"] == "ok" and record["returncode"] == 0 and record["stderr"] == "", "run_status", tag)
        check(digest(stdout) == record["stdout_sha256"], "stdout_sha256", tag)
        local_gzip = base / record["stdout"]
        if local_gzip.exists():
            check(gzip.decompress(local_gzip.read_bytes()) == stdout, "gzip_stdout", tag)
            gzip_verified += 1
        manifest.append(f'{number:04} {record["stdout_sha256"]}\n')
        row = json.loads(stdout)
        check(set(row) == raw_fields, "raw_schema", tag)
        case = cases[record["condition"]]
        per_thread = case[record["pass"] + "_operations"]
        total = per_thread * case["threads"]
        expected_meta = {"backend": record["backend"], "operation": case["operation"],
                         "pattern": case["pattern"], "threads": case["threads"],
                         "operations_per_thread": per_thread, "read_percent": case["read_percent"],
                         "payload_bytes": case["bytes"], "pass": record["pass"], "keys": case["keys"], "shards": 16}
        check(all(row[k] == v for k, v in expected_meta.items()), "raw_identity", tag)
        expected_command = [record["backend"], case["operation"], case["pattern"], str(case["threads"]),
                            str(per_thread), str(case["read_percent"]), str(case["bytes"]), record["pass"], str(case["keys"])]
        check(record["command"] == expected_command, "command", tag)
        check(row["correct"] is True and row["coordinator_pin_ok"] is True, "reported_oracle_and_pinning", tag)
        check(per_thread % 100 == 0, "completed_counts", tag)
        reads = sum(sum((37 * i + 17 * t) % 100 < case["read_percent"] for i in range(100))
                    * (per_thread // 100) for t in range(case["threads"]))
        writes = total - reads
        check((row["completed_reads"], row["completed_writes"]) == (reads, writes), "completed_counts", tag)
        workers = sorted(row["workers"], key=lambda w: w["thread"])
        check([w["thread"] for w in workers] == list(range(case["threads"])), "workers", tag)
        check(len(receipt["environment"]["affinity"]) > case["threads"], "workers", tag)
        for worker in workers:
            check(set(worker) == {"thread", "pin_ok", "start_lag_ns", "finish_ns", "cpu_ns", "checksum", "operations"},
                  "workers", tag)
            check(worker["pin_ok"] is True and worker["operations"] == per_thread, "workers", tag)
            check(all(type(worker[k]) is int and worker[k] >= 0 for k in
                      ("thread", "start_lag_ns", "finish_ns", "cpu_ns", "checksum", "operations")), "workers", tag)
            check(worker["start_lag_ns"] < worker["finish_ns"] <= row["phase_ns"]
                  and worker["checksum"] <= MASK, "worker_bounds", tag)
        cache_key = (case["name"], per_thread)
        if cache_key not in checksum_cache:
            checksum_cache[cache_key] = reconstruct_checksums(case, per_thread)
        expected_checksums = checksum_cache[cache_key]
        if expected_checksums is not None:
            check([w["checksum"] for w in workers] == expected_checksums, "deterministic_checksum", tag)
        elif case["pattern"] == "hot" and case["operation"] == "point" and reads == 0:
            check(sum(w["checksum"] for w in workers) & MASK == (total * (total + 1) // 2) & MASK,
                  "hot_write_checksum_sum", tag)

        check(all(type(row[k]) is int and row[k] > 0 for k in time_fields), "time_values", tag)
        remainder = row["lifecycle_ns"] - row["phase_ns"] - row["validation_ns"] - row["drop_ns"]
        setup_remainder = row["full_lifecycle_ns"] - row["lifecycle_ns"] - row["setup_ns"] - row["prepare_ns"]
        check(remainder >= 0 and setup_remainder >= 0, "wall_clock_nesting", tag)
        worker_cpu = sum(w["cpu_ns"] for w in workers)
        check(worker_cpu <= row["phase_cpu_ns"] <= row["lifecycle_cpu_ns"] <= row["full_lifecycle_cpu_ns"],
              "cpu_clock_nesting", tag)
        check(math.isfinite(record["process_cpu_s"]) and record["process_cpu_s"] * 1e9 >= row["full_lifecycle_cpu_ns"],
              "process_scope", tag)
        check(row["full_lifecycle_ns"] <= record["wall_s"] * 1e9
              and 0 < record["wall_s"] < plan["process_timeout_seconds"], "process_scope", tag)
        formula = {"ops_per_s": total * 1e9 / row["phase_ns"],
                   "lifecycle_ops_per_s": total * 1e9 / row["lifecycle_ns"],
                   "phase_cpu_ns_per_op": row["phase_cpu_ns"] / total}
        derived = {k: row[k] for k in time_fields}
        for key, value in formula.items():
            rounded = float(f"{value:.6f}")
            check(row[key] == rounded, "printed_formula", f"{tag}/{key}")
            quantization_error[key] = max(quantization_error[key], abs(value - row[key]))
            derived[key] = rounded
        derived.update(active_cores=row["phase_cpu_ns"] / row["phase_ns"],
                       lifecycle_cpu_ns_per_op=row["lifecycle_cpu_ns"] / total,
                       full_cpu_ns_per_op=row["full_lifecycle_cpu_ns"] / total,
                       full_ops_per_s=total * 1e9 / row["full_lifecycle_ns"],
                       process_cpu_ns_per_op=record["process_cpu_s"] * 1e9 / total,
                       worker_finish_min_ns=min(w["finish_ns"] for w in workers),
                       worker_finish_max_ns=max(w["finish_ns"] for w in workers),
                       worker_finish_ratio=max(w["finish_ns"] for w in workers) / min(w["finish_ns"] for w in workers),
                       max_start_lag_ns=max(w["start_lag_ns"] for w in workers), worker_cpu_ns_sum=worker_cpu)
        for stage in ("before", "ready", "after_drop"):
            memory = row["memory_" + stage]
            check(set(memory) == {"rss_kib", "pss_kib", "private_dirty_kib"}
                  and all(type(v) is int and v >= 0 for v in memory.values()), "memory_schema", tag)
            check(memory["private_dirty_kib"] <= memory["pss_kib"] <= memory["rss_kib"], "memory_bounds", tag)
            derived.update({stage + "_" + k: v for k, v in memory.items()})
        for name in ("rss_kib", "pss_kib"):
            derived["ready_" + name.replace("_kib", "_delta_kib")] = row["memory_ready"][name] - row["memory_before"][name]
        histogram_time = 0
        for role, count in (("read", reads), ("write", writes)):
            wanted = count if row["pass"] == "latency" else 0
            dist, time_sum, bins = distribution(row[role + "_latency"], wanted, tag + "/" + role)
            derived.update({role + "_" + k: v for k, v in dist.items()})
            histogram_time += time_sum
            histogram_bins += bins
            latency_samples += wanted
            nonempty_histograms += bool(wanted)
        check(histogram_time <= sum(w["finish_ns"] - w["start_lag_ns"] for w in workers), "latency_time_bound", tag)
        groups[(record["condition"], record["backend"], record["pass"])].append(derived)
        observations.append({"number": number, "condition": record["condition"], "backend": record["backend"],
                             "pass": record["pass"], "phase_ns": row["phase_ns"],
                             "lifecycle_gap_ns": remainder, "full_setup_gap_ns": setup_remainder,
                             "start_lag_fraction": derived["max_start_lag_ns"] / row["phase_ns"],
                             "read_samples": derived["read_samples"], "write_samples": derived["write_samples"]})

    expected_groups = {(c["name"], backend, which) for c in cases.values()
                       for backend in c["backends"] for which in ("throughput", "latency")}
    check(set(groups) == expected_groups and len(summaries) == len(groups) == 130, "summary_coverage", "all groups")
    checked_summaries = {}
    for reported in summaries:
        key = tuple(reported[name] for name in ("condition", "backend", "pass"))
        check(key in groups and key not in checked_summaries, "summary_coverage", str(key))
        values = groups[key]
        check(reported["repeats"] == len(values) == plan["repeats"], "summary_repeats", str(key))
        fields = set(values[0])
        check(all(set(v) == fields for v in values) and set(reported) == fields | {"condition", "backend", "pass", "repeats"},
              "summary_schema", str(key))
        rebuilt = {}
        for field in sorted(fields):
            samples = [v[field] for v in values]
            if all(v is None for v in samples):
                expected = None
                check(reported[field] is None, "summary_null", f"{key}/{field}")
            else:
                check(all(isinstance(v, (int, float)) and math.isfinite(v) for v in samples), "summary_numeric", f"{key}/{field}")
                expected = triple(samples)
                check(set(reported[field]) == {"min", "median", "max"}, "summary_aggregate_schema", f"{key}/{field}")
                for statistic, value in expected.items():
                    check(reported[field][statistic] == value, "summary_aggregate_exact", f"{key}/{field}/{statistic}")
            rebuilt[field] = expected
        checked_summaries[key] = rebuilt

    comparisons = []
    for (condition, backend, which), values in sorted(checked_summaries.items()):
        if which != "throughput" or backend == "baseline":
            continue
        baseline = checked_summaries[(condition, "baseline", which)]
        comparisons.append({"condition": condition, "backend": backend,
                            "ops_per_s": values["ops_per_s"], "baseline_ops_per_s": baseline["ops_per_s"],
                            "median_ops_ratio": values["ops_per_s"]["median"] / baseline["ops_per_s"]["median"],
                            "phase_cpu_ns_per_op": values["phase_cpu_ns_per_op"],
                            "baseline_phase_cpu_ns_per_op": baseline["phase_cpu_ns_per_op"],
                            "median_cpu_ratio": values["phase_cpu_ns_per_op"]["median"] / baseline["phase_cpu_ns_per_op"]["median"],
                            "phase_ns": values["phase_ns"]})
    sample_counts = [o[r + "_samples"] for o in observations for r in ("read", "write") if o[r + "_samples"]]
    short = [o for o in observations if o["phase_ns"] < 10_000_000]
    check(sum(r["wall_s"] for r in records) <= receipt["elapsed_seconds"], "campaign_clock", "sum child walls")
    result = {
        "status": "passed", "audit_utc": datetime.now(timezone.utc).isoformat(),
        "auditor_sha256": digest(Path(__file__).read_bytes()),
        "source_commit": commit, "source_tree": tree, "source_files_checked": len(receipt["sources"]),
        "admission_source_files_checked": len(admission["source_sha256"]),
        "binary_sha256": receipt["binary_sha256"], "actual_local_elf_checked": binary_checked,
        "input_sha256": {name: digest((base / name).read_bytes()) for name in
                         ("receipt.json", "runs.jsonl", "schedule.json", "summary.json", "PACKING.json", packing["archive"])},
        "admission_sha256": digest((RESEARCH / "harness/ADMISSION.json").read_bytes()),
        "canonical_stdout_manifest_sha256": digest("".join(manifest).encode()),
        "processes_checked": len(records), "groups_checked": len(groups), "repeats_per_group": plan["repeats"],
        "gzip_copies_checked": gzip_verified, "histograms_checked": len(records) * 2,
        "nonempty_histograms": nonempty_histograms, "histogram_bins_checked": histogram_bins,
        "latency_samples_checked": latency_samples, "max_six_decimal_rounding_error": dict(quantization_error),
        "checks_by_category": dict(sorted(COUNTERS.items())),
        "duration_and_sample_boundaries": {
            "phase_ns": triple([o["phase_ns"] for o in observations]),
            "phases_under_10ms": len(short), "throughput_phases_under_10ms": sum(o["pass"] == "throughput" for o in short),
            "short_phases": short, "lifecycle_unattributed_gap_ns": triple([o["lifecycle_gap_ns"] for o in observations]),
            "full_setup_unattributed_gap_ns": triple([o["full_setup_gap_ns"] for o in observations]),
            "max_start_lag_fraction": max(o["start_lag_fraction"] for o in observations),
            "positive_role_sample_count": triple(sample_counts),
            "p999_observations_strictly_above_selected_rank": triple([n - 1 - ((n - 1) * 999 // 1000) for n in sample_counts])},
        "all_throughput_comparisons": comparisons,
        "limits": [
            "Independent implementation: no import/call of campaign metrics or summarize; no benchmark execution.",
            "The stdout SHA is canonical; gzip recompression need not preserve compressed bytes. The retained XZ archive SHA was checked.",
            "All histogram counts and floor((n-1)*q) ranks were reconstructed from exact bins; no loss of histogram precision.",
            "Latency pass times every operation. Throughput pass records no per-operation latency. Each summary is three per-run statistics, not a pooled percentile or confidence interval.",
            "Raw correct/pinning flags and deterministic reconstructable checksums were checked. Concurrent mixed checksums and actual final table contents cannot be independently reconstructed without interleaving/state traces.",
            "Timer nesting was checked. Lifecycle is phase+validation+Store drop plus clock/transition gaps; full lifecycle additionally includes setup, worker preparation, and read warmup. Oracle construction and final histogram/report generation are outside these engine clocks.",
            "Process CPU includes startup/oracle/reporting work. RSS/PSS describe the measured process and include native payloads, allocator effects, threads and latency buffers; they are not coordination-only byte counts.",
            "Source/tree/admission hashes bind the recorded inputs and executable; this audit is not a reproducible-build proof.",
            "Three short closed-loop fixed-work repetitions on a virtualized host do not establish steady-state server tails, physical-core exclusivity, PMU cache traffic, or general statistical superiority."
        ]
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    print(json.dumps({k: result[k] for k in ("status", "processes_checked", "groups_checked", "gzip_copies_checked",
                                            "histograms_checked", "histogram_bins_checked", "latency_samples_checked",
                                            "actual_local_elf_checked")}, sort_keys=True))


if __name__ == "__main__":
    main()
