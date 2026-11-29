#!/usr/bin/env python3
"""Read-only reconstruction of C5 external results by a non-operator.

Does not import/run the campaign summarizer, benchmark, compiler or generator.
Only the adjacent independent audit JSON is written. Pass the archived ELF path as the single argument.
"""
import csv
import hashlib
import itertools
import json
import math
import statistics
import subprocess
import sys
from collections import Counter, defaultdict
from decimal import Decimal
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
BASE = ROOT / "research/round5-integrated"
RESULTS = BASE / "hardware/results"
SOURCE = "a1d8df5bbb353763d6b5a298525d4c63bb06053f"
assert len(sys.argv) == 2, "supply the preserved actual C5 external executable"
ELF = Path(sys.argv[1])
ENGINES = ["baseline", "side-lazy", "arena-side", "kevy", "valkey"]
MODES = {"throughput": "throughput without operation timers", "latency": "every-operation closed-loop service latency"}
DISPLAY = {"Baseline": "baseline", "Boxed side": "side-lazy", "Arena side": "arena-side", "Kevy Embedded": "kevy", "Valkey TCP": "valkey"}


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def same(actual, expected, context):
    if actual is None or expected is None:
        assert actual is expected, (context, actual, expected)
    elif isinstance(expected, (int, float)):
        assert math.isclose(actual, expected, rel_tol=1e-12, abs_tol=1e-9), (context, actual, expected)
    else:
        assert actual == expected, (context, actual, expected)


def options(argv):
    result = {}
    index = 1
    while index < len(argv):
        name = argv[index]
        assert name.startswith("--") and name not in result, ("argument", name)
        if index + 1 < len(argv) and not argv[index + 1].startswith("--"):
            result[name] = argv[index + 1]
            index += 2
        else:
            result[name] = True
            index += 1
    return result


binary_hash = sha(ELF)
groups = defaultdict(lambda: defaultdict(list))
prefixes = defaultdict(list)
manifests = []
inputs = []
totals = {}
all_rows = []
for short, mode in MODES.items():
    folder = RESULTS / f"c5-external-{short}"
    manifest = json.loads((folder / "manifest.json").read_text())
    completion = json.loads((folder / "completion.json").read_text())
    rows = [json.loads(line) for line in (folder / "runs.jsonl").read_text().splitlines()]
    assert manifest["git_head"] == SOURCE
    assert "release: 1.100.0\n" in manifest["rustc"]
    assert completion == {"all_bindings_unchanged": True, "completed_runs": 60, "hardware_admission": "blocked"}
    assert len(rows) == len(manifest["run_order"]) == 60
    argv = options(manifest["argv"])
    expected_argv = {
        "--output": f"research/round5-integrated/hardware/results/c5-external-{short}",
        "--scratch": f"/workspace/scratch/868b60a32ca6/evidence/c5-external-{short}",
        "--cpus": "0,1,2,3", "--threads": "1,4", "--engines": ",".join(ENGINES),
        "--workloads": "read,mixed50", "--keys": "4096", "--shards": "16", "--payload": "64",
        "--repetitions": "3", "--ops": "100000" if short == "latency" else "5000000",
        "--warmup-ops": "20000", "--seed": "20261129",
        "--cargo-home": "/workspace/scratch/f24e11454917/toolchain/cargo",
        "--valkey": "/workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server",
    }
    expected_argv.update({"--latency": True} if short == "latency" else {"--valkey-ops": "200000"})
    assert argv == expected_argv, ("manifest arguments", short, argv)
    expected_configs = set(itertools.product(range(3), ENGINES, [1, 4], ["read", "mixed50"]))
    assert {(r["repetition"], r["engine"], r["threads"], r["workload"]) for r in rows} == expected_configs
    totals[short] = {"rows": len(rows), "operations": 0, "warmup_operations": 0, "latency_samples": 0, "errors": 0}
    for order, (row, planned) in enumerate(zip(rows, manifest["run_order"])):
        assert row["order"] == order
        for key, expected in planned.items():
            assert row[key] == expected, (short, order, key)
        engine, threads, workload = row["engine"], row["threads"], row["workload"]
        ops = 100_000 if short == "latency" else (200_000 if engine == "valkey" else 5_000_000)
        assert row["ops_per_worker"] == ops
        report, resources = row["report"], row["resources"]
        measurement, config = report["measurement"], report["config"]
        assert report["measurement_mode"] == mode
        assert report["ops_per_worker"] == ops and report["warmup_ops_per_worker"] == 20_000
        assert report["timer_overhead_subtracted"] is False
        assert row["logical_cpu_mask"] == list(range(threads))
        assert resources["initial_observed_affinity"] == ("0" if threads == 1 else "0-3")
        assert resources["exit_code"] == 0 and resources["timed_out"] is False
        assert row["binary_binding_ok"] is True and row["wrapper_memory_accepted_as_total"] is False
        assert (config["keys"], config["payload"], config["shards"], config["threads"], config["workload"]) == (4096, 64, 16, threads, workload)
        assert config["seed"] == 20261129 + row["repetition"] and config["mode"] == "memory"
        assert config["pipeline"] == config["io_threads"] == 1 and config["maintenance_ms"] == 0
        assert config["hot"] is False and config["target_rate"] is None
        assert config["sample_every"] == config["repetitions"] == 1
        assert config["directory"] == str(Path(expected_argv["--scratch"]) / "server-data")
        assert config["valkey_server"] == expected_argv["--valkey"]
        assert config["engine"] == (engine if engine in ["kevy", "valkey"] else "nazo")
        # References use config.engine; the unused candidate selector retains
        # its baseline default for Kevy and Valkey in this fixed driver.
        assert report["candidate_variant"] == (engine if engine in ["side-lazy", "arena-side"] else "baseline")
        workers = measurement["workers"]
        assert len(workers) == threads and {w["worker"] for w in workers} == set(range(threads))
        assert all(w["attempted"] == ops and w["errors"] == 0 and w["first_error"] is None for w in workers)
        total_ops = threads * ops
        assert measurement["attempted_operations"] == measurement["successful_operations"] == total_ops
        assert measurement["errors"] == 0
        assert measurement["checksum"] == sum(w["checksum"] for w in workers)
        elapsed = measurement["elapsed_seconds"]
        assert elapsed > 0 and measurement["throughput_includes_start_finish_barriers"] is True
        assert max(w["finish_ns"] for w in workers) <= elapsed * 1e9 + 2
        same(measurement["operations_per_second"], total_ops / elapsed, (short, order, "rate"))

        client_before, client_after = measurement["client_before"], measurement["client_after"]
        server_before, server_after = measurement["server_before"], measurement["server_after"]
        assert (server_before is not None) == (engine == "valkey")
        assert (server_after is not None) == (engine == "valkey")
        client_cpu = float(Decimal(str(client_after["cpu_seconds"])) - Decimal(str(client_before["cpu_seconds"])))
        server_cpu = None if server_before is None else float(Decimal(str(server_after["cpu_seconds"])) - Decimal(str(server_before["cpu_seconds"])))
        assert client_cpu >= 0 and (server_cpu is None or server_cpu >= 0)
        total_cpu = client_cpu + (0 if server_cpu is None else server_cpu)
        same(measurement["client_cpu_seconds"], client_cpu, (short, order, "client cpu"))
        same(measurement["server_cpu_seconds"], server_cpu, (short, order, "server cpu"))
        same(measurement["total_cpu_seconds"], total_cpu, (short, order, "total cpu"))
        same(measurement["total_mean_cpu_cores"], total_cpu / elapsed, (short, order, "mean cpu"))
        assert measurement["resource_cpu_resolution_seconds"] == 0.01
        endpoints = {}
        for field in ["rss_kib", "pss_kib"]:
            endpoints[field] = [client[field] + (0 if server is None else server[field])
                                for client, server in [(client_before, server_before), (client_after, server_after)]]
            assert measurement["total_endpoint_" + field] == endpoints[field]

        metrics = {
            "phase_ns_per_operation": elapsed * 1e9 / total_ops,
            "operations_per_second": total_ops / elapsed,
            "phase_seconds": elapsed,
            "total_cpu_ns_per_operation": total_cpu * 1e9 / total_ops,
            "total_mean_cpu_cores": total_cpu / elapsed,
            "endpoint_rss_kib": max(endpoints["rss_kib"]),
            "endpoint_pss_kib": max(endpoints["pss_kib"]),
            "last_worker_finish_ns": max(w["finish_ns"] for w in workers),
            "first_worker_finish_ns": min(w["finish_ns"] for w in workers),
        }
        latency = measurement["latency"]
        if short == "latency":
            assert latency["samples"] == total_ops
            assert all(w["latency"]["samples"] == ops for w in workers)
            assert latency["method"] == "nearest rank, no timer subtraction"
            assert latency["max_ns"] == max(w["latency"]["max_ns"] for w in workers)
            for item in [latency] + [w["latency"] for w in workers]:
                sequence = [item[k] for k in ["p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns"]]
                assert sequence == sorted(sequence)
            totals[short]["latency_samples"] += latency["samples"]
        else:
            assert latency is None and all(w["latency"] is None for w in workers)
        for suffix in ["p50_ns", "p95_ns", "p99_ns", "p999_ns", "max_ns"]:
            metrics["run_latency_" + suffix] = None if latency is None else latency[suffix]
        group = (mode, engine, threads, workload)
        for name, value in metrics.items():
            if value is not None:
                groups[group][name].append(value)
            else:
                groups[group][name]
        prefixes[(mode, row["repetition"], threads, workload, ops)].append((engine, measurement["checksum"]))
        totals[short]["operations"] += total_ops
        totals[short]["warmup_operations"] += threads * 20_000
        totals[short]["errors"] += measurement["errors"]
        all_rows.append(row)
    inputs.append({"mode": short, "manifest_sha256": sha(folder / "manifest.json"),
                   "raw_sha256": sha(folder / "runs.jsonl"), "completion_sha256": sha(folder / "completion.json")})
    manifests.append(manifest)

assert manifests[0]["sources"] == manifests[1]["sources"]
assert manifests[0]["binary_sha256"] == manifests[1]["binary_sha256"] == binary_hash
assert manifests[0]["valkey_sha256"] == manifests[1]["valkey_sha256"]
changed_current = []
for path, expected in manifests[0]["sources"].items():
    content = subprocess.run(["git", "show", SOURCE + ":" + path], cwd=ROOT, check=True, capture_output=True).stdout
    assert hashlib.sha256(content).hexdigest() == expected, ("fixed source", path)
    if (ROOT / path).exists() and sha(ROOT / path) != expected:
        changed_current.append(path)
assert len(prefixes) == 36
assert all(len({checksum for _, checksum in entries}) == 1 for entries in prefixes.values())
assert Counter(len(v) for v in prefixes.values()) == {4: 12, 1: 12, 5: 12}
assert totals["throughput"]["operations"] == 606_000_000
assert totals["latency"]["operations"] == totals["latency"]["latency_samples"] == 15_000_000
assert sum(t["warmup_operations"] for t in totals.values()) == 6_000_000

computed = {}
for key, metrics in groups.items():
    computed[key] = {name: {"observations": len(values), "median": statistics.median(values) if values else None,
                            "min": min(values) if values else None, "max": max(values) if values else None}
                     for name, values in metrics.items()}
assert len(computed) == 40
published = json.loads((RESULTS / "c5-external-summary.json").read_text())
assert published["rows"] == 120 and published["equal_prefix_checksum_groups"] == 36
assert len(published["summary"]) == 40
assert len({(x["mode"], x["engine"], x["threads"], x["workload"]) for x in published["summary"]}) == 40
metric_aggregates = 0
for group in published["summary"]:
    key = (group["mode"], group["engine"], group["threads"], group["workload"])
    assert group["repetitions"] == 3 and group["binary_sha256"] == binary_hash
    assert set(group["metrics"]) == set(computed[key])
    assert group["logical_masks"] == [list(range(group["threads"]))]
    assert group["cpu_tick_resolution_seconds"] == [0.01]
    expected_ops = 100_000 if key[0] == MODES["latency"] else (200_000 if key[1] == "valkey" else 5_000_000)
    assert group["operations_per_worker"] == [expected_ops]
    for metric, values in computed[key].items():
        for statistic, value in values.items():
            same(group["metrics"][metric][statistic], value, (key, metric, statistic))
        metric_aggregates += 1

csv_rows = list(csv.DictReader((RESULTS / "c5-external-summary.csv").open()))
assert len(csv_rows) == 40
assert {(r["mode"], r["engine"], int(r["threads"]), r["workload"]) for r in csv_rows} == set(computed)
for row in csv_rows:
    key = (row["mode"], row["engine"], int(row["threads"]), row["workload"])
    assert int(row["repetitions"]) == 3 and row["binary_sha256"] == binary_hash
    for metric, values in computed[key].items():
        for statistic in ["median", "min", "max"]:
            raw = row[metric + "_" + statistic]
            same(None if raw == "" else float(raw), values[statistic], ("csv", key, metric, statistic))


def triple(values, digits):
    return f'{values["median"]:.{digits}f} [{values["min"]:.{digits}f}–{values["max"]:.{digits}f}]'


table_counts = Counter()
table_keys = defaultdict(set)
report_path = BASE / "hardware/C5_EXTERNAL_RESULTS.md"
for line in report_path.read_text().splitlines():
    if not line.startswith("|"):
        continue
    cells = [x.strip() for x in line.strip("|").split("|")]
    if cells[0] not in DISPLAY:
        continue
    engine, threads = DISPLAY[cells[0]], int(cells[1])
    if len(cells) == 4:
        for offset, workload in [(2, "read"), (3, "mixed50")]:
            key = (MODES["throughput"], engine, threads, workload)
            assert cells[offset] == triple(computed[key]["phase_ns_per_operation"], 3), ("throughput table", key)
            table_counts["throughput_configurations"] += 1
            table_keys["throughput"].add(key[1:])
    elif len(cells) == 5:
        key = (MODES["latency"], engine, threads, cells[2])
        for offset, metric in [(3, "run_latency_p99_ns"), (4, "run_latency_p999_ns")]:
            assert cells[offset] == triple(computed[key][metric], 0), ("tail table", key, metric)
        table_counts["tail_configurations"] += 1
        table_keys["tail"].add(key[1:])
    elif len(cells) == 6:
        key = (MODES["throughput"], engine, threads, cells[2])
        assert cells[3] == triple(computed[key]["total_mean_cpu_cores"], 3), ("cpu table", key)
        assert int(cells[4]) == computed[key]["endpoint_rss_kib"]["median"]
        assert int(cells[5]) == computed[key]["endpoint_pss_kib"]["median"]
        table_counts["resource_configurations"] += 1
        table_keys["resource"].add(key[1:])
    else:
        raise AssertionError(("unexpected table", cells))
assert table_counts == {"throughput_configurations": 20, "tail_configurations": 20, "resource_configurations": 20}
assert all(keys == set(itertools.product(ENGINES, [1, 4], ["read", "mixed50"])) for keys in table_keys.values())
validation_path = RESULTS / "c5-external-validation.json"
validation = json.loads(validation_path.read_text())
assert validation["sources_equal_between_passes"] and validation["binary_equal_between_passes"] and validation["valkey_equal_between_passes"]
for short in MODES:
    value = validation["inputs"]["c5-external-" + short]
    assert value["git_head"] == SOURCE
    assert value["rows"] == totals[short]["rows"]
    assert value["measured_operations"] == totals[short]["operations"]
    assert value["warmup_operations"] == totals[short]["warmup_operations"]
    assert value["operation_errors"] == 0 and value["all_bindings_unchanged"]
    assert value["observed_affinity_pairs"] == [[1, "0"], [4, "0-3"]]
    assert value["raw_sha256"] == next(x["raw_sha256"] for x in inputs if x["mode"] == short)
assert validation["checksum_group_scope"]["multi_engine_groups"] == 24
assert validation["checksum_group_scope"]["valkey_only_shorter_prefix_singleton_groups"] == 12

receipt = {
    "reviewer": "representation_math; independent of external measurement and summarizer authorship",
    "status": "all independent numerical and report-table checks passed",
    "source_checkpoint": SOURCE,
    "script_sha256": sha(Path(__file__)),
    "archived_elf": str(ELF), "binary_sha256": binary_hash,
    "inputs": inputs, "fixed_source_files_verified": len(manifests[0]["sources"]),
    "current_files_changed_after_c5": changed_current,
    "totals": totals,
    "summary_configurations": len(computed), "metric_aggregates_verified": metric_aggregates,
    "summary_json_sha256": sha(RESULTS / "c5-external-summary.json"),
    "summary_csv_sha256": sha(RESULTS / "c5-external-summary.csv"),
    "report_sha256": sha(report_path), "report_table_configurations": table_counts,
    "operator_validation_sha256": sha(validation_path),
    "equal_prefix_groups": len(prefixes),
    "nontrivial_cross_engine_groups": sum(len(v) > 1 for v in prefixes.values()),
    "singleton_valkey_throughput_groups": sum(len(v) == 1 for v in prefixes.values()),
    "prefix_group_sizes": dict(Counter(len(v) for v in prefixes.values())),
    "limitations": [
        "Raw individual latency vectors are not retained; within-run quantiles cannot be independently reconstructed from timestamps.",
        "Checked all retained quantile aggregations, sample counts, monotonicity and worker maxima; repetitions were not pooled.",
        "Endpoint RSS/PSS totals are simultaneous before/after client+server sums, not continuous peaks.",
        "Process CPU uses 10 ms counters; software CPU ratio is not a hardware or topology measurement.",
        "Checked every pinned source against its Git blob and the archived actual C5 executable.",
        "This audit executed no benchmark, compiler, campaign summarizer or hardware probe.",
    ],
    "checker_origin": "Adapted from the independent C4 reconstruction, with C5 source, five-engine plan and 60-row pass sizes; no campaign summarizer is imported or executed.",
    "recomputed_summary": [dict(mode=k[0], engine=k[1], threads=k[2], workload=k[3], metrics=v)
                           for k, v in sorted(computed.items())],
}
target = BASE / "audit/c5-external-independent.json"
target.write_text(json.dumps(receipt, indent=2) + "\n")
print(json.dumps({k: v for k, v in receipt.items() if k not in ["recomputed_summary", "limitations"]}, indent=2))
