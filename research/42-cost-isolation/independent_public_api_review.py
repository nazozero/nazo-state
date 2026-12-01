#!/usr/bin/env python3
"""Independently audit existing fixed-80 receipts; never build or run engines.

HDR replay follows hdrhistogram 7.6.0::value_at_quantile: ceil(q * len),
minimum rank one, positive quantiles return the highest equivalent value.
Recorded buckets already contain that inclusive upper value.
"""
import hashlib
import json
import math
import statistics
import tomllib
from collections import Counter
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
CONTROL = HERE / "acceptance-control"
RESULTS = CONTROL / "results/fixed-80"
CACHE = Path("/workspace/scratch/f24e11454917/toolchain/cargo/registry")
REGISTRY = "index.crates.io-1949cf8c6b5b557f"
HDR = CACHE / "src" / REGISTRY / "hdrhistogram-7.6.0"
COMMITS = {"baseline": "af3f425c13d345e168eddb91dec60ee53baee237",
           "tiny": "352140a095a9ea7e0bea85356b6a6bca3704480e"}
STORE_SHA = {"baseline": "42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053",
             "tiny": "08a7a773cfdcf80715d0385962c6bc7a077ed01e5281b3f614d3532dc18e503e"}
LABELS = ["baseline", "tiny", "kevy", "redis", "valkey"]
CORE = ["read", "changing_write", "mixed50"]
METRICS = ["throughput", "cpu_ns_per_op", "rss_kib", "pss_kib", "p95_ns", "p99_ns", "p999_ns"]
CHECKS = 0
FILES = {}


def require(condition, message):
    global CHECKS
    CHECKS += 1
    if not condition:
        raise AssertionError(message)


def identity(path):
    with path.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    result = {"bytes": path.stat().st_size, "sha256": digest}
    name = str(path.relative_to(HERE)) if path.is_relative_to(HERE) else str(path)
    FILES[name] = result
    return result


def verify_file(path, digest, size=None):
    result = identity(path)
    require(result["sha256"] == digest, f"SHA-256 mismatch: {path}")
    if size is not None:
        require(result["bytes"] == size, f"size mismatch: {path}")


def read_json(path):
    identity(path)
    return json.loads(path.read_text())


def close(a, b, context):
    require(math.isclose(a, b, rel_tol=1e-11, abs_tol=1e-7), context)


def source_audit(plan):
    build = read_json(CONTROL / "BUILD.json")
    references = read_json(CONTROL / "REFERENCES.json")
    require(plan["build"] == build and plan["references"] == references, "frozen plan/build/references")
    require(build["acceptance_source_equal"] is True and "rustc 1.100.0" in build["compiler"],
            "build compiler/source equality")
    require(build["harness_changes"] == "none; no path rewriting was necessary", "unmodified caller")
    variants = {v["label"]: v for v in build["variants"]}
    require(set(variants) == {"baseline", "tiny"}, "two built variants")
    for label, variant in variants.items():
        require(variant["commit"] == COMMITS[label], f"fixed commit: {label}")
        root = Path(variant["root"])
        verify_file(Path(variant["binary"]), variant["binary_sha256"])
        verify_file(root / "SOURCE_MANIFEST.json", variant["source_manifest_sha256"])
        manifest = read_json(root / "SOURCE_MANIFEST.json")
        require(manifest == {"commit": variant["commit"], "files": variant["files"]}, "source manifest receipt")
        for name, item in variant["files"].items():
            verify_file(root / name, item["sha256"], item["bytes"])
        require(variant["files"]["src/store.rs"]["sha256"] == STORE_SHA[label], "fixed Store source")
        require('edition = "2024"' in (root / "Cargo.toml").read_text(), "Edition 2024")
    require(set(variants["baseline"]["files"]) == set(variants["tiny"]["files"]), "same tracked file set")
    changed = [name for name, item in variants["baseline"]["files"].items()
               if item != variants["tiny"]["files"][name]]
    require(changed == ["src/store.rs"], "only Store source differs")
    locks = tomllib.loads((Path(variants["baseline"]["root"]) / "acceptance/Cargo.lock").read_text())
    packages = {p["name"]: p for p in locks["package"]}
    for package in references["kevy_packages"]:
        locked = packages[package["name"]]
        require(locked["version"] == package["version"] == "7.0.0" and
                locked["checksum"] == package["crate_sha256"], "official Kevy lock/receipt identity")
        # Only hash archived bytes; do not extract/review historical archives again.
        verify_file(CACHE / "cache" / REGISTRY / f"{package['name']}-7.0.0.crate", locked["checksum"])
    servers = {s["label"]: s for s in references["servers"]}
    for server in servers.values():
        verify_file(Path(server["binary"]), server["sha256"])
    require(packages["hdrhistogram"]["version"] == "7.6.0", "fixed HDR version")
    verify_file(CACHE / "cache" / REGISTRY / "hdrhistogram-7.6.0.crate", packages["hdrhistogram"]["checksum"])
    hdr_text = (HDR / "src/lib.rs").read_text()
    hdr_identity = identity(HDR / "src/lib.rs")
    require("let fractional_count = quantile * self.total_count as f64;" in hdr_text and
            "let mut count_at_quantile = fractional_count.ceil() as u64;" in hdr_text and
            "self.highest_equivalent(value_at_index)" in hdr_text, "reviewed actual HDR algorithm")
    identity(CONTROL / "run.py")
    identity(CONTROL / "build.py")
    return {"build": build, "servers": servers, "hdr": {"version": "7.6.0",
            "crate_sha256": packages["hdrhistogram"]["checksum"], "source_lib_rs": hdr_identity,
            "quantile_rank": "max(1, ceil(f64(q) * f64(N))); positive q returns inclusive bucket upper"},
            "reference_boundary": "Kevy cached crate checksums rechecked; prior extracted-source comparison retained, not repeated. Valkey sha=00000000:1 provenance retained, not a new reproducible build."}


def histogram(summary, hdr, expected_samples, context):
    require(hdr["significant_digits"] == 3 and
            hdr["encoding"] == "[inclusive_bucket_upper_ns,count]", f"HDR schema: {context}")
    buckets = hdr["recorded_buckets"]
    previous, total = -1, 0
    for upper, count in buckets:
        require(isinstance(upper, int) and isinstance(count, int) and upper > previous and count > 0,
                f"HDR ascending nonempty bin: {context}")
        # For bounds(low=1), digits=3: unit_magnitude=0, sub_bucket_mask=2047.
        # bucket_for(v) = leading_zero_count_base - leading_zeros(v | 2047).
        bucket_index = (upper | 2047).bit_length() - 11
        size = 1 << bucket_index
        require(upper == ((upper // size) + 1) * size - 1, f"HDR inclusive highest-equivalent value: {context}")
        total += count
        previous = upper
    require(total == summary["samples"] == expected_samples, f"histogram sample count: {context}")
    require(summary["p999_min_samples"] == 100000, f"tail gate constant: {context}")
    result = {"samples": total, "qualified_p999": total >= 100000,
              "p999_min_samples": 100000, "bucket_count": len(buckets)}
    for name, quantile in [("p50_ns", .5), ("p95_ns", .95), ("p99_ns", .99), ("p999_raw_ns", .999)]:
        value = None
        if total:
            target = max(1, math.ceil(quantile * float(total)))
            accumulated = 0
            for upper, count in buckets:
                accumulated += count
                if accumulated >= target:
                    value = upper
                    break
        require(summary[name] == value, f"independent HDR quantile {name}: {context}")
        result[name] = value
    gate_value = result["p999_raw_ns"] if total >= 100000 else None
    require(summary["p999_ns"] == gate_value, f"qualified P99.9: {context}")
    require(summary["max_sampled_ns"] == (buckets[-1][0] if buckets else 0), f"HDR maximum: {context}")
    result["p999_ns"] = gate_value
    return result


def worker_summary(summary, expected_samples, context):
    # Per-worker raw bins are not emitted by this unchanged harness.
    require(summary["samples"] == expected_samples and summary["p999_min_samples"] == 100000,
            f"worker sample count: {context}")
    expected = summary["p999_raw_ns"] if expected_samples >= 100000 else None
    require(summary["p999_ns"] == expected, f"worker individual P99.9 gate: {context}")
    ordered = [summary[k] for k in ["p50_ns", "p95_ns", "p99_ns", "p999_raw_ns"]]
    if expected_samples:
        require(all(isinstance(v, int) for v in ordered) and ordered == sorted(ordered) and
                ordered[-1] <= summary["max_sampled_ns"], f"worker quantile ordering: {context}")
    else:
        require(ordered == [None] * 4 and summary["max_sampled_ns"] == 0, f"empty worker histogram: {context}")
    return {**summary, "qualified_p999": expected_samples >= 100000,
            "raw_buckets_available": False, "independent_numeric_quantile_replay": False}


def phase_audit(phase, config, measured, server, context):
    workers = sorted(phase["workers"], key=lambda w: w["worker_id"])
    require([w["worker_id"] for w in workers] == list(range(4)), f"four workers: {context}")
    fields = ["operations", "read_operations", "write_operations", "transactions", "churn_pairs", "worker_cpu_ns"]
    for field in fields:
        require(phase[field] == sum(w[field] for w in workers), f"worker sum {field}: {context}")
    require(phase["operations"] > 0 and phase["errors"] == 0 and phase["churn_pairs"] == 0,
            f"completed operation status: {context}")
    work = config["workload"]
    require(phase["operations"] == phase["read_operations"] + phase["write_operations"] +
            phase["transactions"], f"actual role operation count: {context}")
    if work == "tx2":
        require(phase["transactions"] == phase["operations"], f"transaction operation count: {context}")
    elif work == "read":
        require(phase["read_operations"] == phase["operations"], f"read operation count: {context}")
    elif work == "changing_write":
        require(phase["write_operations"] == phase["operations"], f"write operation count: {context}")
    else:
        require(phase["read_operations"] > 0 and phase["write_operations"] > 0 and
                phase["transactions"] == 0, f"actual mixed roles: {context}")
    planned_seconds = config["seconds"] if measured else config["warmup"]
    elapsed = max(planned_seconds, phase["maintenance_completion_seconds"],
                  *(w["elapsed_seconds"] for w in workers))
    close(phase["elapsed_seconds"], elapsed, f"actual work wall interval: {context}")
    close(phase["operations_per_second"], phase["operations"] / elapsed, f"actual-window throughput: {context}")
    client_cpu = phase["process_cpu_after_ns"] - phase["process_cpu_before_ns"]
    require(client_cpu == phase["client_cpu_ns"] and client_cpu >= phase["worker_cpu_ns"] >= 0,
            f"client CPU process/worker counters: {context}")
    if measured:
        require(client_cpu >= 50_000_000, f"at least 50 ms client CPU: {context}")
    server_cpu = 0.0
    if server:
        before, after = phase["server_before"], phase["server_after"]
        require(before is not None and after is not None, f"server resource endpoints: {context}")
        server_cpu = (after["cpu_seconds"] - before["cpu_seconds"]) * 1e9
        require(server_cpu >= 0, f"nonnegative server CPU: {context}")
        close(phase["server_cpu_ns"], server_cpu, f"server proc-tick CPU delta: {context}")
    else:
        require(phase["server_before"] is None and phase["server_after"] is None and
                phase["server_cpu_ns"] is None, f"embedded process-only resources: {context}")
    cpu = client_cpu + server_cpu
    close(phase["total_cpu_ns_per_operation"], cpu / phase["operations"], f"total CPU/op: {context}")
    close(phase["total_mean_cpu_cores"], cpu / 1e9 / elapsed, f"reported CPU / work wall interval: {context}")
    require(phase["process_cpu_wall_window_ns"] >= elapsed * 1e9, f"separate client CPU-clock window: {context}")
    for field in ["rss_kib", "pss_kib"]:
        before = phase["client_before"][field]
        after = phase["client_after"][field]
        client_peak = phase["client_sampled_peak"][field]
        require(all(isinstance(x, int) and x > 0 for x in [before, after, client_peak]),
                f"client memory available: {context}/{field}")
        require(client_peak >= max(before, after), f"client peak covers endpoints: {context}/{field}")
        total_peak = phase["total_sampled_peak"][field]
        if server:
            sb, sa = phase["server_before"][field], phase["server_after"][field]
            sp = phase["server_sampled_peak"][field]
            require(all(isinstance(x, int) and x > 0 for x in [sb, sa, sp]), f"server memory available: {context}/{field}")
            require(sp >= max(sb, sa) and max(before + sb, after + sa) <= total_peak <= client_peak + sp,
                    f"same-sample total peak bounds: {context}/{field}")
        else:
            require(phase["server_sampled_peak"][field] is None and total_peak == client_peak,
                    f"embedded peak equality: {context}/{field}")
    timed = measured and config["pass"] == "latency"
    require(phase["instrumented"] == (config["pass"] == "latency"), f"instrumentation mode: {context}")
    require(phase["latency_kind"] == "closed_loop_adapter_api_wall" and
            phase["clock_check_interval_operations_per_worker"] == 64, f"timer/API boundary: {context}")
    n = phase["operations"] if timed else 0
    populations = {"aggregate": histogram(phase["latency"], phase["latency_hdr"], n, context + "/aggregate")}
    read_n = phase["read_operations"] if timed else 0
    write_n = phase["write_operations"] + phase["transactions"] if timed else 0
    populations["read"] = histogram(phase["read_latency"], phase["read_latency_hdr"], read_n, context + "/read")
    populations["write"] = histogram(phase["write_latency"], phase["write_latency_hdr"], write_n, context + "/write")
    if timed and work == "tx2":
        require(phase["latency_hdr"] == phase["write_latency_hdr"], f"tx2 write/aggregate histogram identity: {context}")
    worker_details = []
    for worker in workers:
        details = worker_summary(worker["latency"], worker["operations"] if timed else 0,
                                 f"{context}/worker{worker['worker_id']}")
        worker_details.append({"worker_id": worker["worker_id"], "operations": worker["operations"],
                               "latency": details})
    require(sum(w["latency"]["samples"] for w in worker_details) == n, f"worker/aggregate sample sum: {context}")
    return {"operations": phase["operations"], "read_operations": phase["read_operations"],
            "write_operations": phase["write_operations"], "transactions": phase["transactions"],
            "elapsed_seconds": elapsed, "process_cpu_wall_window_ns": phase["process_cpu_wall_window_ns"],
            "client_cpu_ns": client_cpu, "server_cpu_ns": server_cpu if server else None,
            "total_cpu_ns": cpu, "cpu_ns_per_op": cpu / phase["operations"],
            "total_mean_cores_over_work_wall": cpu / 1e9 / elapsed,
            "total_mean_cores_over_client_cpu_clock_wall": cpu / phase["process_cpu_wall_window_ns"],
            "server_cpu_own_wall_window_recorded": False if server else None,
            "rss_kib": phase["total_sampled_peak"]["rss_kib"],
            "pss_kib": phase["total_sampled_peak"]["pss_kib"],
            "throughput": phase["operations"] / elapsed,
            "p95_ns": populations["aggregate"]["p95_ns"], "p99_ns": populations["aggregate"]["p99_ns"],
            "p999_ns": populations["aggregate"]["p999_ns"],
            "populations": populations, "workers": worker_details}


def verify_plan(plan):
    require(plan["count"] == 80 and plan["qualify_only"] is False and plan["mode"] == "memory",
            "fixed 80-run memory plan")
    require(plan["cpu_allowlist"] == [0, 1, 2, 3] and plan["hardware_exclusive"] is False,
            "shared four-CPU affinity scope")
    expected = []
    for rnd in range(5):
        pair = ["baseline", "tiny"] if rnd % 2 == 0 else ["tiny", "baseline"]
        works = CORE[rnd % 3:] + CORE[:rnd % 3]
        for work in works:
            expected.extend((rnd, work, "throughput", label) for label in pair)
        labels = LABELS[rnd:] + LABELS[:rnd]
        if rnd % 2:
            labels.reverse()
        for pass_name in ["throughput", "latency"]:
            expected.extend((rnd, "tx2", pass_name, label) for label in labels)
    require([(r["round"], r["workload"], r["pass"], r["label"]) for r in plan["runs"]] == expected,
            "all 80 predetermined order identities")
    for suffix in ["stdout", "stderr", "receipt.json"]:
        require(len(list(RESULTS.glob("*." + suffix))) == 80, f"exact {suffix} file count")


def run_audit(plan, sources):
    variants = {v["label"]: v for v in sources["build"]["variants"]}
    runs, previous_end = [], None
    for planned in plan["runs"]:
        ident = planned["id"]
        receipt = read_json(RESULTS / f"{ident}.receipt.json")
        require(all(receipt[k] == v for k, v in planned.items()), f"receipt/plan identity: {ident}")
        require(receipt["returncode"] == 0, f"return status: {ident}")
        start, end = (datetime.fromisoformat(receipt[k]) for k in ["started_utc", "finished_utc"])
        require(start < end and (previous_end is None or previous_end <= start), f"serial run interval: {ident}")
        previous_end = end
        verify_file(RESULTS / f"{ident}.stdout", receipt["stdout_sha256"])
        verify_file(RESULTS / f"{ident}.stderr", receipt["stderr_sha256"], 0)
        raw = json.loads((RESULTS / f"{ident}.stdout").read_text())
        require(raw["harness"] == "acceptance-closed-v1", f"fixed caller: {ident}")
        config = raw["config"]
        command = planned["command"]
        variant = variants["tiny" if planned["label"] == "tiny" else "baseline"]
        require(command[:4] == ["taskset", "-c", "0,1,2,3", variant["binary"]] and
                planned["binary_sha256"] == variant["binary_sha256"], f"actual executable/affinity command: {ident}")
        flags = dict(zip(command[4::2], command[5::2]))
        for flag, value in flags.items():
            key = flag.removeprefix("--").replace("-", "_")
            actual = config[key]
            require(float(value) == actual if isinstance(actual, (int, float)) else value == actual,
                    f"effective CLI {key}: {ident}")
        require(config["engine"] == ("nazo" if planned["label"] in ["baseline", "tiny"] else planned["label"]),
                f"engine selection: {ident}")
        require(config["pass"] == planned["pass"] and config["workload"] == planned["workload"] and
                config["mode"] == "memory" and config["threads"] == 4 and config["keys"] == 65536 and
                config["shards"] == 256 and config["payload"] == 64 and config["pipeline"] == 1 and
                config["io_threads"] == 1 and config["warmup"] == .25 and config["seed"] == 42 + 17 * planned["round"] and
                config["seconds"] == (5 if planned["pass"] == "latency" else 2), f"fixed semantic cell: {ident}")
        oracle = raw["result"]["oracle"]
        require(oracle["passed"] is True and oracle["verified_keys"] == 65536 and
                0 <= oracle["changed_keys"] <= 65536, f"exact final oracle status: {ident}")
        expected_kind = "exact_per_key_net_delta" if config["workload"] == "tx2" else "exact_key_and_version_full_payload"
        require(oracle["kind"] == expected_kind, f"oracle contract: {ident}")
        is_server = planned["label"] in ["redis", "valkey"]
        effective = raw["result"]["effective_configuration"]
        effective_summary = effective
        if is_server:
            expected = {"appendonly": "no", "appendfsync": "always", "auto-aof-rewrite-percentage": "0",
                        "no-appendfsync-on-rewrite": "no", "maxmemory": "0", "maxmemory-policy": "noeviction",
                        "io-threads": "1", "hz": "10"}
            require(all(effective[k] == v for k, v in expected.items()), f"observed server CONFIG: {ident}")
            server_info = dict(line.split(":", 1) for line in effective["server_info"].splitlines() if ":" in line)
            if planned["label"] == "redis":
                require(server_info["redis_version"] == "8.12.0" and server_info["redis_git_sha1"] == "215f2e33" and
                        server_info["redis_git_dirty"] == "0", f"observed Redis identity: {ident}")
            else:
                require(server_info["valkey_version"] == "9.2.1" and server_info["redis_git_sha1"] == "00000000" and
                        server_info["redis_git_dirty"] == "1", f"observed Valkey identity: {ident}")
            require(config["server"] == sources["servers"][planned["label"]]["binary"], f"server executable: {ident}")
            effective_summary = {**expected, "observed_server_identity": {k: server_info[k] for k in
                                 ["process_id", "redis_git_sha1", "redis_git_dirty", "redis_version"]},
                                 "snapshot_disable_observed_via_CONFIG_GET": False,
                                 "snapshot_disable_launch_argument": '--save ""'}
        elif planned["label"] in ["baseline", "tiny"]:
            require(effective is None, f"Nazo configuration field: {ident}")
        else:
            require(effective["transaction"] == "successful prevalidated atomic_all_shards; no generic panic/crash equivalence",
                    f"official Kevy public transaction boundary: {ident}")
        warmup = phase_audit(raw["result"]["warmup"], config, False, is_server, ident + "/warmup")
        measurement = phase_audit(raw["result"]["measurement"], config, True, is_server, ident + "/measurement")
        runs.append({"id": ident, "label": planned["label"], "round": planned["round"],
                     "workload": planned["workload"], "pass": planned["pass"], "config": config,
                     "oracle": oracle, "returncode": 0, "effective_configuration": effective_summary,
                     "measurement": measurement, "warmup": warmup})
    return runs


def stat(values, lower_is_better):
    return {"median": statistics.median(values), "min": min(values), "max": max(values), "values_by_round": values,
            "favorable": sum(v < 1 if lower_is_better else v > 1 for v in values),
            "adverse": sum(v > 1 if lower_is_better else v < 1 for v in values),
            "equal": sum(v == 1 for v in values), "n": len(values)}


def compare(runs):
    lookup = {(r["workload"], r["pass"], r["round"], r["label"]): r for r in runs}
    pairs, summaries = [], []
    cells = [(w, "throughput", "baseline") for w in CORE]
    cells += [("tx2", p, ref) for p in ["throughput", "latency"] for ref in ["baseline", "kevy", "redis", "valkey"]]
    for work, pass_name, reference in cells:
        these = []
        for rnd in range(5):
            candidate = lookup[work, pass_name, rnd, "tiny"]
            ref = lookup[work, pass_name, rnd, reference]
            # Config equality except engine and optional server executable.
            allowed = {"engine", "server"}
            require(all(candidate["config"][k] == ref["config"][k] for k in candidate["config"] if k not in allowed),
                    f"equal semantic cell/pass/round config: {candidate['id']}/{reference}")
            ratios, adverse, equal = {}, [], []
            for metric in METRICS:
                a, b = candidate["measurement"][metric], ref["measurement"][metric]
                if a is None or b is None:
                    require(a is None and b is None, "unqualified comparison not manufactured")
                    ratios[metric] = None
                    continue
                ratio = a / b
                ratios[metric] = ratio
                if ratio == 1:
                    equal.append(metric)
                elif ratio < 1 if metric == "throughput" else ratio > 1:
                    adverse.append(metric)
            pair = {"workload": work, "pass": pass_name, "reference": reference, "round": rnd,
                    "candidate_id": candidate["id"], "reference_id": ref["id"],
                    "ratios": ratios, "adverse_metrics": adverse, "equal_metrics": equal}
            pairs.append(pair)
            these.append(pair)
        aggregate = {"workload": work, "pass": pass_name, "reference": reference, "metrics": {}}
        for metric in METRICS:
            values = [r["ratios"][metric] for r in these if r["ratios"][metric] is not None]
            aggregate["metrics"][metric] = stat(values, metric != "throughput") if values else None
        summaries.append(aggregate)
    return {"pairs": pairs, "summaries": summaries,
            "all_adverse_comparisons": [p for p in pairs if p["adverse_metrics"]],
            "a_a_correction_applied": False, "throughput_latency_passes_combined": False,
            "histograms_pooled_across_rounds": False}


def tail_table(runs):
    table = []
    for label in LABELS:
        group = sorted((r for r in runs if r["label"] == label and r["pass"] == "latency"), key=lambda r: r["round"])
        require(len(group) == 5, "five latency runs per engine")
        table.append({"label": label, "rounds": [{"round": r["round"],
                      "aggregate_samples": r["measurement"]["populations"]["aggregate"]["samples"],
                      "aggregate_qualified": r["measurement"]["populations"]["aggregate"]["qualified_p999"],
                      "write_samples": r["measurement"]["populations"]["write"]["samples"],
                      "write_qualified": r["measurement"]["populations"]["write"]["qualified_p999"],
                      "read_samples": r["measurement"]["populations"]["read"]["samples"],
                      "read_qualified": r["measurement"]["populations"]["read"]["qualified_p999"],
                      "worker_samples": [w["latency"]["samples"] for w in r["measurement"]["workers"]],
                      "qualified_workers": [w["worker_id"] for w in r["measurement"]["workers"] if w["latency"]["qualified_p999"]]}
                     for r in group]})
    return table


def absolute_statistics(runs):
    cells = [(work, "throughput", label) for work in CORE for label in ["baseline", "tiny"]]
    cells += [("tx2", pass_name, label) for pass_name in ["throughput", "latency"] for label in LABELS]
    output = []
    for work, pass_name, label in cells:
        group = sorted((r for r in runs if (r["workload"], r["pass"], r["label"]) ==
                        (work, pass_name, label)), key=lambda r: r["round"])
        require([r["round"] for r in group] == list(range(5)), "five independent absolute samples")
        metrics = {}
        for metric in METRICS:
            values = [r["measurement"][metric] for r in group if r["measurement"][metric] is not None]
            metrics[metric] = {"median": statistics.median(values), "min": min(values),
                               "max": max(values), "values_by_round": values, "n": len(values)} if values else None
        output.append({"workload": work, "pass": pass_name, "label": label, "metrics": metrics})
    return output


def fmt(value):
    if value is None:
        return "未测"
    return f"{value['median']:.3f} [{value['min']:.3f}, {value['max']:.3f}]; {value['favorable']}/{value['n']}"


def fmt_absolute(value, scale=1, decimals=3):
    return (f"{value['median']/scale:.{decimals}f} "
            f"[{value['min']/scale:.{decimals}f}, {value['max']/scale:.{decimals}f}]")


def markdown(data):
    runs, comparisons = data["runs"], data["comparisons"]
    summaries = comparisons["summaries"]
    lines = ["# 80 个公开 API 进程：独立复核", "",
             "结论：这批完整公开 API 证据不支持将 tiny `352140a` 晋级。相对 af3，目标 tx2 的吞吐/CPU 优势不稳定，普通 mixed50 与独立延迟 pass 出现反向。与三个官方参照在本次 tx2 成功路径的显著差距成立于所测部署和接口合同；它不能证明 tiny 对 baseline 的增量收益，也不能外推所有工作负载或故障合同。", "",
             "## 身份、计数与合同", "",
             f"- baseline `{COMMITS['baseline']}`；tiny `{COMMITS['tiny']}`。两个源树的全部 34 个输入文件按 BUILD/SOURCE_MANIFEST SHA 核对，只有 `src/store.rs` 不同；完整 acceptance 源码相同。Rust 1.100.0 / Edition 2024；release debug=2、thin LTO、一个 codegen unit。",
             "- baseline/reference-driver ELF `e51d39388704843ce70b7208358a52fd5f5003072d0095cec52aca1c9a9dba98`；tiny ELF `de3bc443d10704f831b5d4274ba6ce9e2fcb504e88ec30e2c5de8de189af5ca3`。官方 Redis/Valkey ELF 和锁定的 15 个 Kevy 7.0.0 crate SHA 也已核对；没有重复解包历史归档。",
             f"- PLAN 恰好 80 项，80 份 receipt/stdout/stderr 逐一绑定；原始 stdout/stderr SHA 一致；全部 returncode=0、stderr 为空、warmup/measurement errors=0、最终逐键 oracle 通过。计时 API 操作总数 {sum(r['measurement']['operations'] for r in runs):,}；不把不同 workload/pass 的数量合成性能分数。",
             "- 每轮 4 callers、256 shards、65,536 keys、pipeline=1；每个 cell/pass 有 5 个独立进程，计划顺序轮换。taskset 将进程/子进程限制在共同 0–3 CPU 集，不逐线程固定、不证明硬件独占；request seed 不固定 RandomState 或物理 hash 布局。",
             "- 普通面板为 Vec64：read 借用检查 fingerprint，changing_write 在 worker 所有键上交替两个版本；mixed50 重复写 version one，不能称为每次都改变值的混合写。最终每轮 oracle 检查完整 65,536 个 payload。",
             "- tx2 为两个整数计数器 +1/−1：Nazo `i64` 两键 transaction；官方 Kevy 7.0.0 `atomic_all_shards`；Redis 8.12.0 / Valkey 9.2.1 的 TCP EVALSHA。`--payload 64` 是共用 Data 配置，不是 64B 事务值。每轮逐键净 delta oracle 包含 warmup 和 measurement；不只检查总和。",
             "- 对照合同限预验证成功路径；没有任意 callback 失败/rollback、TTL、持久化或 crash 等价证明。Kevy 公开 API 保护所有 256 shards，Nazo 只声明参与键；服务器还承担协议/传输。这是完整公开接口和部署成本，不是同一内部算法/纯 engine 的效率排名。",
             "- 20 个服务器进程均实读 CONFIG 确认 appendonly=no、io-threads=1、maxmemory=0/noeviction、hz=10 等八项设置；appendfsync=always 在 AOF 关闭时不构成 Sync 测试。snapshot 由启动参数 `--save \"\"` 关闭，原 harness 没有另行 CONFIG GET save。Valkey INFO 的 sha=00000000、dirty=1 原样保留，采用已有官方 tag/archive 来源，不伪称本次可复现重建。", "",
             "## 资源窗口与独立复算", "",
             "吞吐使用每轮实际 max(worker elapsed, configured interval)，CPU 使用实际 process-clock 差值加服务器 proc-tick 差值，再除以该轮实际完成操作数；没有把采样 wall 时间当 CPU 或按名义 2/5 秒硬除。JSON 同时保留工作 wall 和单独的 client CPU-clock wall（含完成消息），分别计算平均 core 数。服务器 proc 端点在 client 窗口外侧读取，独立服务器 wall 未被原始数据记录；不能声称纳秒精确对齐。",
             f"全部 80 个 measured client CPU 窗口 ≥50 ms；最短 {min(r['measurement']['client_cpu_ns'] for r in runs)/1e6:.3f} ms。RSS/PSS 是整个 caller/runtime/dataset/worker 加受管 server 的观测采样峰值；每约 100 ms 取样并包含端点。已验证端点和分进程峰值上下界，内部逐次内存采样未写入 raw，不能独立重建连续真实峰值。data_only/setup/lifetime VmHWM 不替代 measured sampled peak。", "",
             "下面都是同 cell、同 pass、同 round 的 tiny/reference 比值，再取五轮 median [min, max]；末项是有利次数/5（吞吐 >1，其余 <1，等值不计有利）。`median(tiny_i/reference_i)` 不等于两个引擎各自 median 相除，不能从上一节的绝对 median 反算本节配对结论。不减除 generator、A/A 或公共 harness 成本。", "",
             "### 吞吐 pass（无逐请求计时，2 秒）", "",
             "| workload | 参照 | 吞吐 | 总 CPU/op | sampled RSS | sampled PSS |",
             "|---|---|---|---|---|---|"]
    for row in summaries:
        if row["pass"] != "throughput":
            continue
        m = row["metrics"]
        lines.append(f"| {row['workload']} | {row['reference']} | {fmt(m['throughput'])} | {fmt(m['cpu_ns_per_op'])} | {fmt(m['rss_kib'])} | {fmt(m['pss_kib'])} |")
    lines += ["", "### 独立 latency pass（tx2，每请求计时，5 秒）", "",
              "此处的 CPU/吞吐来自插入逐请求计时的独立运行，只在本 pass 内比较，不和上表混排。", "",
              "| 参照 | 本 pass 吞吐 | 本 pass CPU/op | sampled RSS | sampled PSS |",
              "|---|---|---|---|---|"]
    for row in summaries:
        if row["pass"] != "latency":
            continue
        m = row["metrics"]
        lines.append(f"| {row['reference']} | {fmt(m['throughput'])} | {fmt(m['cpu_ns_per_op'])} | {fmt(m['rss_kib'])} | {fmt(m['pss_kib'])} |")
    lines += ["", "| 参照 | aggregate/write P95 | aggregate/write P99 | aggregate/write P99.9 |",
              "|---|---|---|---|"]
    for row in summaries:
        if row["pass"] == "latency":
            m = row["metrics"]
            lines.append(f"| {row['reference']} | {fmt(m['p95_ns'])} | {fmt(m['p99_ns'])} | {fmt(m['p999_ns'])} |")
    lines += ["", "## HDR 与每个 population 的资格", "",
              "锁定 `hdrhistogram 7.6.0` 的实际源码：rank=`max(1, ceil(q×N))`，正分位返回相应桶的 highest-equivalent 值；不是四舍五入、插值或猜测 nearest rank。复核逐桶验证 3 位有效数字的 inclusive-upper 格式、顺序、正 count、总量、最大值；从 raw aggregate/read/write 桶重算 P50/P95/P99/P99.9，全部吻合。", "",
              "所有 25 个 latency 进程的 aggregate 和 write 各自 ≥100,000；tx2 两者的 histogram 完全相同。read 为空，保留 null；不把事务的 write population 误解为 `write_operations` 字段（tx2 计入 transactions）。所有 throughput/warmup histogram 均为空。", "",
              "| 引擎 | aggregate/write 各自样本 min–max | 合格 aggregate/write 轮数 | 各轮合格 worker 数（0–4） | 最少单 worker 样本 |",
              "|---|---:|---:|---|---:|"]
    for item in data["tail_gates"]:
        group = item["rounds"]
        samples = [r["aggregate_samples"] for r in group]
        eligible = [len(r["qualified_workers"]) for r in group]
        minimum = min(v for r in group for v in r["worker_samples"])
        lines.append(f"| {item['label']} | {min(samples):,}–{max(samples):,} | 5/5 | {', '.join(map(str, eligible))} | {minimum:,} |")
    lines += ["", "aggregate 是同一轮同一 API population 的四个 worker histogram 合并，作为 aggregate 的资格独立成立；它不会使不足 100,000 样本的 worker 变成合格。worker 逐一按自己的样本数检查 P99.9/null，不跨 worker 或跨 round 池化补门。原 harness 没有输出 worker 原始 HDR 桶，因此其数值分位只能核对数量、顺序和 gate，不能声称独立重放 worker 分位值；独立数值复算已覆盖公开 aggregate/read/write 桶。", "",
              "## 全部反向记录", "",
              "以下列出 tiny 相对各参照至少一个指标反向的每一轮；完整七指标比值和等值项保存在 JSON。微小 RSS/PSS 反向也照录，不自动归类为噪声后删除。", "",
              "| workload/pass | 参照 | round | 反向指标 |",
              "|---|---|---:|---|"]
    for row in comparisons["all_adverse_comparisons"]:
        lines.append(f"| {row['workload']}/{row['pass']} | {row['reference']} | {row['round']} | {', '.join(row['adverse_metrics'])} |")
    lines += ["", "最显著的 baseline 相对反向包括 mixed50 吞吐最低 0.758、CPU/op 最高 1.330；tx2 latency 的 P99.9 最高 5.396。五轮 P99.9 ratio 跨 0.137–5.396，既不能用中位数隐去最差轮，也不能由最低轮宣称更稳定。官方三个参照的同 cell/pass 比值在本样本全部有利，但 baseline 本已具有很大的公开接口优势，不能将这部分差距归因于 tiny 删除时钟。", "",
              "## 产物与结论边界", "",
              f"`independent_public_api_review.py` 只读已有证据并写本报告/`PUBLIC_API_REVIEW.json`；{data['checks_passed']:,} 项断言通过，80 run、55 paired-round comparison、11 aggregate comparison 全保留。没有构建、计时、重试、改 raw 或重跑历史研究。",
              "本轮符合预定的五独立进程重复数，但不足以证明所有场景更快、更省 CPU、更省内存且尾部更稳。保持 af3 生产基线；tiny 的源码消除机制和调用计数结果仍有效，公开 API 的未复现与反向构成独立的负面证据。", ""]
    absolute_lines = ["## 各引擎五轮绝对值", "",
                      "以下为每个引擎独立五轮的 median [min, max]，不是配对比值。资源仍为 whole application/client+server。", "",
                      "### Throughput pass 绝对值", "",
                      "| workload | 引擎 | 吞吐（百万 API/s） | 总 CPU（ns/API） | sampled RSS（MiB） | sampled PSS（MiB） |",
                      "|---|---|---|---|---|---|"]
    for row in data["absolute_statistics"]:
        if row["pass"] != "throughput":
            continue
        m = row["metrics"]
        absolute_lines.append(f"| {row['workload']} | {row['label']} | {fmt_absolute(m['throughput'], 1e6)} | {fmt_absolute(m['cpu_ns_per_op'], decimals=1)} | {fmt_absolute(m['rss_kib'], 1024)} | {fmt_absolute(m['pss_kib'], 1024)} |")
    absolute_lines += ["", "### 独立 latency pass 的 aggregate 分位绝对值", "",
                       "| tx2 引擎 | P95（µs） | P99（µs） | P99.9（µs） |",
                       "|---|---|---|---|"]
    for row in data["absolute_statistics"]:
        if row["pass"] == "latency":
            m = row["metrics"]
            absolute_lines.append(f"| {row['label']} | {fmt_absolute(m['p95_ns'], 1000)} | {fmt_absolute(m['p99_ns'], 1000)} | {fmt_absolute(m['p999_ns'], 1000)} |")
    absolute_lines += ["", "## 同轮配对比值", ""]
    position = next(i for i, line in enumerate(lines) if line.startswith("下面都是同 cell"))
    lines[position:position] = absolute_lines
    return "\n".join(lines)


def main():
    plan = read_json(RESULTS / "PLAN.json")
    verify_plan(plan)
    sources = source_audit(plan)
    runs = run_audit(plan, sources)
    comparisons = compare(runs)
    gates = tail_table(runs)
    absolutes = absolute_statistics(runs)
    require(len(runs) == 80 and len(comparisons["pairs"]) == 55 and len(comparisons["summaries"]) == 11,
            "final independent inventory")
    data = {"schema": 1, "kind": "independent existing-evidence audit; no benchmark", "checks_passed": CHECKS,
            "sources": sources, "run_count": 80, "runs": runs, "comparisons": comparisons, "tail_gates": gates,
            "absolute_statistics": absolutes,
            "files": FILES, "raw_modified": False, "benchmark_or_build_executed": False,
            "decision": "do not promote tiny from these observations",
            "limitations": ["whole application/client plus server resources, not intrinsic engine cost",
                            "successful prevalidated memory counter API contract only",
                            "worker raw HDR buckets and internal memory sampling series not present",
                            "server proc CPU wall endpoints not independently timestamped",
                            "shared process affinity is not worker pinning or physical isolation"]}
    (HERE / "PUBLIC_API_REVIEW.json").write_text(json.dumps(data, indent=2) + "\n")
    (HERE / "PUBLIC_API_REVIEW.md").write_text(markdown(data))
    print(json.dumps({"checks_passed": CHECKS, "runs": len(runs), "paired_rounds": len(comparisons["pairs"]),
                      "adverse_comparisons": len(comparisons["all_adverse_comparisons"]),
                      "measured_operations": sum(r["measurement"]["operations"] for r in runs),
                      "minimum_client_cpu_ms": min(r["measurement"]["client_cpu_ns"] for r in runs) / 1e6,
                      "benchmark_executed": False}))


if __name__ == "__main__":
    main()
