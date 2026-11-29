#!/usr/bin/env python3
"""Independently replay the new native evidence; never execute a benchmark."""
import argparse
from collections import defaultdict
import gzip
import hashlib
import json
import math
from pathlib import Path
import statistics


ROOT = Path(__file__).resolve().parents[3]
MASK = (1 << 64) - 1
SEED = 0x4D595DF4D0F33173
TARGET = 0x936821E547AC19BD


def sha(data):
    return hashlib.sha256(data).hexdigest()


def sequence(count, keys, seed):
    state = seed
    for _ in range(count):
        state ^= (state << 13) & MASK
        state ^= state >> 7
        state ^= (state << 17) & MASK
        state &= MASK
        yield state & (keys - 1)


def oracle(work, keys, operations):
    # A separate scalar model. Final native contents are checked inside each
    # child; the saved evidence does not export those contents for another read.
    values = [None if work == "tx-churn" and k % 2 else k + 1 for k in range(keys)]
    checksum = 0
    warm = min(1000, operations)
    for measured, count, seed in [(False, warm, SEED ^ 13), (True, operations, SEED)]:
        for key in sequence(count, keys, seed):
            if work == "read" or work == "sparse-expire":
                output = values[key]
            elif work == "overwrite":
                values[key] = key ^ TARGET
                output = values[key]
            elif work == "tx2":
                values[key] = (values[key] + 1) & MASK
                values[key ^ 1] = (values[key ^ 1] - 1) & MASK
                output = (values[key] + values[key ^ 1]) & MASK
            elif work == "tx-churn":
                first = key & ~1
                output = values[first] if values[first] is not None else values[first + 1]
                values[first], values[first + 1] = values[first + 1], values[first]
            elif work == "no-due-sweep":
                output = 0
            else:
                raise AssertionError(f"unreviewed workload: {work}")
            if measured:
                checksum = (checksum + output) & MASK
    return {"checksum": checksum, "residents": sum(v is not None for v in values), "warm": warm}


def close(actual, expected):
    assert math.isfinite(actual) and math.isclose(actual, expected, rel_tol=2e-12, abs_tol=1e-8), (actual, expected)


def quantiles(histogram, samples):
    assert sum(count for _, count in histogram) == samples
    assert all(isinstance(value, int) and value >= 0 and isinstance(count, int) and count > 0 for value, count in histogram)
    assert all(histogram[i][0] < histogram[i + 1][0] for i in range(len(histogram) - 1))
    ranks = {"p50_ns": (samples + 1) // 2,
             "p95_ns": (samples * 95 + 99) // 100,
             "p99_ns": (samples * 99 + 99) // 100,
             "p999_ns": (samples * 999 + 999) // 1000}
    cumulative = 0
    result = {}
    for value, count in histogram:
        cumulative += count
        for name, rank in ranks.items():
            if name not in result and cumulative >= rank:
                result[name] = value
    result["max_ns"] = histogram[-1][0]
    return result


def describe(values):
    return {"median": statistics.median(values), "min": min(values), "max": max(values), "values": values}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    directory = args.directory.resolve()
    manifest = json.loads((directory / "manifest.json").read_text())
    receipt = json.loads((directory / "receipt.json").read_text())
    build = json.loads((directory / "build-receipt.json").read_text())
    raw = gzip.decompress((directory / "runs.jsonl.gz").read_bytes())
    assert sha(raw) == receipt["runs_sha256"]
    rows = [json.loads(line) for line in raw.splitlines()]
    interruption = receipt.get("interruption")
    interruption_review = None
    if interruption is not None:
        interrupted = gzip.decompress((directory / interruption["archive"]).read_bytes())
        assert sha(interrupted) == interruption["interrupted_prefix_sha256"]
        prefix_lines = interrupted.splitlines(keepends=True)
        completed_prefix = []
        for line in prefix_lines:
            try:
                completed_prefix.append(json.loads(line))
            except json.JSONDecodeError:
                break
        retained = interruption["valid_rows_retained"]
        assert len(completed_prefix) == retained == 46
        assert completed_prefix == rows[:retained]
        assert b"".join(prefix_lines[:retained]) == b"".join(raw.splitlines(keepends=True)[:retained])
        assert len(prefix_lines) == retained + 1, "unexpected additional interrupted observations"
        assert interruption["incomplete_row_repeated"] == retained + 1 == 47
        assert interruption["valid_rows_replayed"] == 0
        assert sha((ROOT / "research/42-complete-engine-round8/native/resume.py").read_bytes()) == receipt["resume_controller_sha256"]
        interruption_review = {"cause": interruption["cause"], "complete_prefix_rows_retained_byte_for_byte": retained, "truncated_observations_retained": 1, "incomplete_observation_repeated": 47, "valid_rows_replayed": 0, "resume_controller_verified": True}
    plan = manifest["runs"]
    expected_count = 45 if manifest["smoke"] else 135
    assert len(rows) == len(plan) == receipt["completed_rows"] == receipt["expected_rows"] == expected_count
    assert receipt["all_children_successful"] is True
    assert manifest["affinity"] == [0]
    assert build["elf_sha256"] == receipt["elf_sha256"]
    assert build["source_sha256"] == receipt["source_sha256"]
    for filename, expected in receipt["source_sha256"].items():
        assert sha((ROOT / filename).read_bytes()) == expected, filename
    assert sha((ROOT / "research/42-baseline-round7/baseline_store.rs").read_bytes()) == "802e96bfd78dec73ecac30f5ab4984721fe6d3fad225a05a4766ab3f65a3dfd4"
    assert sha((ROOT / "research/42-complete-engine-round8/audit/control_store.rs").read_bytes()) == "6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9"
    binary = Path(build["elf"])
    binary_verified = binary.exists()
    if binary_verified:
        assert sha(binary.read_bytes()) == receipt["elf_sha256"]

    observations = defaultdict(list)
    paired = defaultdict(dict)
    oracle_cache = {}
    checked_samples = 0
    checked_histograms = 0
    logical_operations = 0
    lifecycle_objects = 0
    lifecycle_transactions = 0
    conditions = set()
    memory_anomalies = []
    examined = defaultdict(set)
    for index, (row, task) in enumerate(zip(rows, plan), 1):
        assert row["index"] == index and row["returncode"] == 0
        for key, value in task.items():
            assert row[key] == value, (index, key)
        condition = tuple(task[k] for k in ["rep", "mode", "engine", "workload", "keys", "phase", "ops"])
        assert condition not in conditions
        conditions.add(condition)
        assert row["argv"] == [str(binary), task["mode"], task["engine"], task["workload"], str(task["keys"]), "256", "1", str(task["ops"]), task["phase"]]
        output = json.loads(row["stdout"])
        assert output["schema"] == 1
        for key in ["mode", "engine", "workload", "keys", "phase"]:
            assert output[key] == task[key]
        assert output["shards"] == 256 and output["threads"] == 1
        assert output["ops_per_worker"] == task["ops"] and output["trace_seed"] == SEED
        result = output["result"]
        metrics = {}
        snapshots = [("empty", result["memory_empty"])]
        if task["mode"] == "native":
            key = (task["workload"], task["keys"], task["ops"])
            if key not in oracle_cache:
                oracle_cache[key] = oracle(*key)
            expected = oracle_cache[key]
            assert result["verified_keys"] == task["keys"]
            assert result["verified_residents"] == expected["residents"]
            assert result["warmup_operations"] == expected["warm"]
            measurement = result["measurement"]
            assert result["expected_checksum"] == measurement["checksum"] == expected["checksum"]
            operations = task["ops"]
            assert measurement["operations"] == operations
            elapsed = measurement["elapsed_ns"]
            assert isinstance(elapsed, int) and elapsed > 0
            close(measurement["ns_per_operation"], elapsed / operations)
            close(measurement["operations_per_second"], operations * 1e9 / elapsed)
            cpu = measurement["process_cpu_ns"]
            if cpu is not None:
                assert isinstance(cpu, int) and cpu >= 0
                close(measurement["cpu_ns_per_operation"], cpu / operations)
                metrics["cpu_ns_per_operation"] = measurement["cpu_ns_per_operation"]
            metrics["ns_per_operation"] = measurement["ns_per_operation"]
            metrics["operations_per_second"] = measurement["operations_per_second"]
            latency = measurement["latency"]
            if task["phase"] == "latency":
                assert latency["samples"] == operations
                reconstructed = quantiles(latency["histogram_ns"], operations)
                for name, value in reconstructed.items():
                    expected_quantile = None if name == "p999_ns" and operations < 100_000 else value
                    assert latency[name] == expected_quantile, (index, name)
                    if expected_quantile is not None:
                        metrics[name] = value
                checked_samples += operations
                checked_histograms += 1
            else:
                assert latency is None
            seen = result["examined_including_warmup"]
            if task["workload"] != "sparse-expire":
                assert seen == 0
            else:
                assert seen >= operations + expected["warm"]
            examined[(task["workload"], task["phase"], operations)].add(seen)
            logical_operations += operations
            snapshots += [("populated", result["memory_populated"]), ("before", measurement["before"]), ("after", measurement["after"])]
            for stage, snapshot in snapshots[1:]:
                for memory_key in ["rss_kib", "pss_kib", "lifetime_rss_peak_kib"]:
                    if snapshot[memory_key] is not None:
                        metrics[f"{stage}_{memory_key}"] = snapshot[memory_key]
        else:
            assert task["mode"] == "life" and task["phase"] == "throughput" and task["ops"] == 1
            n = task["keys"]
            assert result["created"] == result["dropped"] == result["verified_values"] == 4 * n
            stages = result["stages"]
            expected_phases = [("insert_n", n), ("grow_n_to_2n", n), ("replace_all_pairs", 2 * n), ("remove_and_drop_2n", 2 * n), ("drop_empty_store", 0)]
            assert len(stages) == len(expected_phases)
            snapshots.append(("constructed", result["memory_constructed"]))
            for stage, (name, count) in zip(stages, expected_phases):
                assert stage["phase"] == name and stage["objects"] == count
                assert stage["elapsed_ns"] > 0
                if name == "replace_all_pairs":
                    assert stage["transactions"] == n
                    metrics["replace_pair_ns_per_transaction"] = stage["elapsed_ns"] / n
                    if stage["process_cpu_ns"] is not None:
                        metrics["replace_pair_cpu_ns_per_transaction"] = stage["process_cpu_ns"] / n
                metrics[f"{name}_elapsed_ns"] = stage["elapsed_ns"]
                if stage["process_cpu_ns"] is not None:
                    assert stage["process_cpu_ns"] >= 0
                    metrics[f"{name}_cpu_ns"] = stage["process_cpu_ns"]
                snapshots.append((name, stage["memory"]))
                for memory_key in ["rss_kib", "pss_kib", "lifetime_rss_peak_kib"]:
                    if stage["memory"][memory_key] is not None:
                        metrics[f"{name}_{memory_key}"] = stage["memory"][memory_key]
            metrics["lifecycle_measured_elapsed_ns"] = sum(stage["elapsed_ns"] for stage in stages)
            lifecycle_objects += result["created"]
            lifecycle_transactions += n
        snapshots.append(("after_store_drop", result["memory_after_store_drop"]))
        last_peak = None
        for name, snapshot in snapshots:
            for memory_key in ["rss_kib", "pss_kib", "lifetime_rss_peak_kib"]:
                if snapshot[memory_key] is not None:
                    metrics[f"{name}_{memory_key}"] = snapshot[memory_key]
            peak = snapshot["lifetime_rss_peak_kib"]
            rss = snapshot["rss_kib"]
            if peak is not None and last_peak is not None and peak < last_peak:
                memory_anomalies.append({"index": index, "snapshot": name, "kind": "VmHWM_decreased", "previous": last_peak, "current": peak})
            if peak is not None and rss is not None and rss > peak:
                memory_anomalies.append({"index": index, "snapshot": name, "kind": "VmRSS_exceeds_VmHWM", "rss": rss, "peak": peak})
            last_peak = peak
        cell = (task["mode"], task["workload"], task["phase"], task["engine"])
        observations[cell].append((task["rep"], metrics))
        paired[(task["rep"], task["mode"], task["workload"], task["phase"])][task["engine"]] = metrics

    # All three controls use the same hash and physical membership in these
    # scalar tests; sweep examination totals must agree independently of time.
    assert all(len(values) == 1 for values in examined.values())
    repeats = 1 if manifest["smoke"] else 3
    summaries = []
    for cell, runs in sorted(observations.items()):
        assert len(runs) == repeats
        runs.sort()
        names = set(runs[0][1])
        assert all(set(metrics) == names for _, metrics in runs)
        summaries.append({"mode": cell[0], "workload": cell[1], "phase": cell[2], "engine": cell[3], "metrics": {name: describe([metrics[name] for _, metrics in runs]) for name in sorted(names)}})
    ratios = defaultdict(list)
    for (rep, mode, work, phase), engines in sorted(paired.items()):
        assert set(engines) == {"baseline", "f7", "candidate"}
        for reference in ["baseline", "f7"]:
            for metric in engines["candidate"]:
                denominator = engines[reference][metric]
                if denominator > 0:
                    ratios[(mode, work, phase, reference, metric)].append({"rep": rep, "ratio": engines["candidate"][metric] / denominator})
    paired_summary = [{"mode": k[0], "workload": k[1], "phase": k[2], "reference": k[3], "metric": k[4], "median_ratio": statistics.median(x["ratio"] for x in v), "minimum_ratio": min(x["ratio"] for x in v), "maximum_ratio": max(x["ratio"] for x in v), "candidate_lower_rounds": sum(x["ratio"] < 1 for x in v), "rounds": v} for k, v in sorted(ratios.items())]
    report = {"accepted": True, "review_type": "independent numeric replay; no benchmark rerun", "smoke": manifest["smoke"], "completed_rows": len(rows), "native_rows": sum(r["mode"] == "native" for r in rows), "lifecycle_rows": sum(r["mode"] == "life" for r in rows), "native_timed_operations": logical_operations, "native_histograms_recomputed": checked_histograms, "native_histogram_samples": checked_samples, "native_oracle_conditions": len(oracle_cache), "lifecycle_native_objects_created_and_dropped": lifecycle_objects, "lifecycle_replacement_transactions": lifecycle_transactions, "interruption_review": interruption_review, "retained_memory_anomalies": memory_anomalies, "source_and_evidence_hashes_verified": True, "original_elf_available_and_verified": binary_verified, "elf_sha256": receipt["elf_sha256"], "raw_rows_sha256": sha(raw), "summaries": summaries, "paired_candidate_ratios": paired_summary, "limits": ["Logged terminal values are not exported; exact every-key/payload validation occurs in each inspected child program.", "Process CPU is measured execution cost, not fixed-arrival utilization.", "Histograms include timer overhead and scheduling; these are closed-loop service times.", "Memory snapshots include live traces, sample buffers, model/JSON objects and allocator retention.", "Same guest affinity is not physical CPU exclusivity or a PMU guarantee.", "Pairing by repeat does not establish statistical significance or isolate hardware causality.", "Successful complete rows do not erase the separately retained ENOSPC interruption."]}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, separators=(",", ":")) + "\n")
    print(json.dumps({k: report[k] for k in ["accepted", "completed_rows", "native_histograms_recomputed", "native_histogram_samples", "native_timed_operations", "lifecycle_native_objects_created_and_dropped", "lifecycle_replacement_transactions"]}))


if __name__ == "__main__":
    main()
