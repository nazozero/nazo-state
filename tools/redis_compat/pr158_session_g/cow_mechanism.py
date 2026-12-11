#!/usr/bin/env python3
"""Frozen supplemental TopK process measurements; never substitute for service cells."""
import argparse
import importlib.util
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import traceback

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent

def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    result = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(result)
    return result

controller = module("topk_cow_controller", HERE / "cow_cloud.py")
shared = module("topk_cow_shared_runner", HERE / "run.py")
base = shared.base
require, save, sha, receipt = controller.require, controller.save, controller.sha, controller.receipt


def verify_build(path, expected, contract):
    binding = json.loads(path.read_text())
    require(binding["schema"] == "pr158.session-g.topk-cow.mechanism-build.v1" and binding["complete"],
            "Incomplete supplemental linkage")
    product_receipt = binding["product_manifest"]
    product_path = Path(product_receipt["path"])
    require(receipt(product_path) == product_receipt,
            "Original product manifest changed")
    product = json.loads(product_path.read_text())
    require(product["complete"] and product["source"] == binding["source"]
            and product["source"]["head"] == expected["commit"] and product["source"]["tree"] == expected["tree"]
            and not product["source"]["untracked"] and product["source"]["diff_sha256"] == controller.EMPTY_SHA,
            "Supplement did not link the exact clean product")
    require(binding["profile"] == product["profile"] == contract["profile"]
            and binding["core_features_exact"] == contract["core_features_exact"], "Product/profile differs")
    require(binding["native_library_at_link"] == product["libraries"]["nazo_state"]
            and binding["rustc"] == product["rustc"] and "release: 1.100.0" in product["rustc"].splitlines(),
            "Link-time library/compiler differs")
    require(binding["source_files"] == {name: receipt(HERE / name) for name in contract["supplement_files"]},
            "Supplement source differs between arms or from the frozen harness")
    binary = Path(binding["binary"]["path"])
    require(receipt(binary) == binding["binary"], "Supplement ELF changed")
    # First-party rlibs are cleaned between product builds. Only their original
    # link-time receipts are evidence; the frozen executable is checked now.
    return binding


def validate_row(row, bins, phase, contract):
    samples = row["samples"]
    fixture = contract["mechanism_fixture"]
    width_key = "width_wide_borrowed" if row["workload"] == "topk-cow-wide-borrowed" else "width_direct_owned"
    expected_fixture = {"fixture_k": fixture["k"], "fixture_width": fixture[width_key],
        "fixture_depth": fixture["depth"], "fixture_decay_bits": int(fixture["decay_bits_hex"], 16),
        "fixture_count": fixture["resident_count"], "fixture_amount": fixture["amount"],
        "fixture_seed": int(fixture["seed_hex"], 16)}
    require(all(row[key] == value for key, value in expected_fixture.items()), "Actual fixture/seed differs")
    milliseconds = contract["window_ms"][phase]
    require(samples > 0 and row["seconds"] > 0 and math.isfinite(row["seconds"]), "Invalid measured interval")
    require(row["commands"] == row["primary_commands"] == samples and row["batch_commands"] == 1,
            "The measured unit is one complete declared operation")
    require(row["completed_batches"] == samples + contract["samples"]["warmup_batches"], "Warmup/replay count differs")
    require(row["minimum_samples_met"] == (samples >= contract["samples"]["minimum"])
            and row["time_target_met"] == (row["seconds"] >= milliseconds / 1000)
            and row["p99_reportable"] == (samples >= 1000 and not row["debug_assertions"]),
            "Sample/time/P99 attribution differs")
    require(samples <= contract["samples"]["maximum"], "Sample cap exceeded")
    require(all(count > 0 and upper >= 0 for upper, count in bins)
            and all(a[0] < b[0] for a, b in zip(bins, bins[1:]))
            and sum(count for _, count in bins) == samples, "Incomplete histogram")
    for percentile in (50, 99):
        rank = (samples * percentile + 99) // 100
        for upper, count in bins:
            rank -= count
            if rank <= 0:
                require(upper / 1000 == row[f"p{percentile}_us"], "Independent quantile differs")
                break
    require(row["cpu_total_ns"] == row["process_sample_after"]["cpu_ns"]
            - row["process_sample_before"]["cpu_ns"] >= 0, "CPU interval differs")
    for metric, value in (("commands_per_second", samples / row["seconds"]),
                          ("primary_commands_per_second", samples / row["seconds"]),
                          ("cpu_ns_per_command", row["cpu_total_ns"] / samples),
                          ("cpu_ns_per_primary_command", row["cpu_total_ns"] / samples)):
        require(math.isclose(row[metric], value, rel_tol=1e-12, abs_tol=0), "Independent rate differs: " + metric)
    for metric in ("rss_kib", "pss_kib", "peak_rss_kib"):
        require(row[metric] == row["process_sample_after"][metric], "Memory attribution differs")


def one(args, contract, role, manifest_path, binding, surface, block, ordinal):
    output = args.output / f"{ordinal:04d}-{block}-{role}-{args.workload}"
    output.mkdir()
    histogram, actual, expected = (output / name for name in ("histogram.txt", "final-actual.bin", "final-expected.bin"))
    binary = Path(binding["binary"]["path"])
    require(sha(binary) == binding["binary"]["sha256"], "Executable changed before invocation")
    milliseconds = contract["window_ms"][args.phase]
    command = [str(binary), args.workload, str(milliseconds)]
    env = dict(os.environ, MIN_SAMPLES=str(contract["samples"]["minimum"]),
               MAX_SAMPLES=str(contract["samples"]["maximum"]), MAX_MS=str(contract["caps"]["cell_max_ms"]),
               WARMUP_BATCHES=str(contract["samples"]["warmup_batches"]), HISTOGRAM=str(histogram),
               FINAL_ACTUAL=str(actual), FINAL_EXPECTED=str(expected))
    timeout = contract["caps"]["barrier_seconds"]
    child = None
    try:
        with (output / "driver.log").open("w") as stderr:
            child = subprocess.Popen(command, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     stderr=stderr, text=True, bufsize=1,
                                     preexec_fn=lambda: os.sched_setaffinity(0, args.cpus))
            try:
                require(base.read_result(child, timeout) == {"phase": "ready"}, "Unexpected ready barrier")
                before = base.sample(child.pid)
                child.stdin.write("run\n"); child.stdin.flush()
                require(base.read_result(child, timeout) == {"phase": "measured"}, "Unexpected measured barrier")
                after = base.sample(child.pid)
                child.stdin.write("finish\n"); child.stdin.flush()
                raw = base.read_result(child, timeout)
                require(child.wait(timeout=timeout) == 0, "Driver/oracle failed")
            finally:
                if child.poll() is None:
                    child.kill()
                child.wait()
                child.stdin.close(); child.stdout.close()
        require(raw["workload"] == args.workload and raw["final_state_verified"]
                and not raw["debug_assertions"], "Supplement workload/oracle/build mismatch")
        operation = "native_sketch_update" if surface == "mechanism-native" else "direct_owned_topk_add"
        require(raw["operation"] == operation, "Supplement operation unit changed")
        require(actual.read_bytes() == expected.read_bytes()
                and actual.stat().st_size == raw["final_encoded_bytes"], "Persisted complete oracle bytes differ")
        cpu = after["cpu_ns"] - before["cpu_ns"]
        result = {**raw, "block": block, "role": role, "surface": surface, "mode": "memory",
                  "profile": binding["profile"], "source": binding["source"], "command": command,
                  "mechanism_manifest": str(manifest_path), "mechanism_manifest_sha256": sha(manifest_path),
                  "driver_sha256": binding["binary"]["sha256"], "supplement_source_files": binding["source_files"],
                  "measurement_scope": contract["mechanism_fixture"]["timed_unit"][args.workload],
                  "not_end_to_end_service": surface == "mechanism-owned",
                  "cpu_scope": contract["mechanism_fixture"]["cpu_scope"],
                  "memory_scope": contract["mechanism_fixture"]["memory_scope"],
                  "cpu_total_ns": cpu, "cpu_ns_per_command": cpu / raw["commands"],
                  "cpu_ns_per_primary_command": cpu / raw["primary_commands"],
                  "commands_per_second": raw["commands"] / raw["seconds"],
                  "primary_commands_per_second": raw["primary_commands"] / raw["seconds"],
                  "process_sample_before": before, "process_sample_after": after,
                  **{metric: after[metric] for metric in ("rss_kib", "pss_kib", "peak_rss_kib")},
                  "p99_reportable": raw["samples"] >= 1000 and not raw["debug_assertions"],
                  "histogram": str(histogram), "histogram_sha256": sha(histogram),
                  "final_actual": {"path": str(actual), **receipt(actual)},
                  "final_expected": {"path": str(expected), **receipt(expected)},
                  "reopen": None, "wal_file_bytes": None}
        bins = [tuple(map(int, line.split())) for line in histogram.read_text().splitlines()]
        validate_row(result, bins, args.phase, contract)
        save(output / "result.json", result)
        return result
    except BaseException as error:
        save(output / "failure.json", {"block": block, "role": role, "workload": args.workload,
            "command": command, "error_type": type(error).__name__, "message": str(error),
            "complete_state_files_preserved_if_written": True})
        raise


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--role", action="append", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cpus", type=base.cpu_set, required=True)
    parser.add_argument("--workload", choices=("topk-cow-wide-borrowed", "topk-cow-direct-owned"), required=True)
    parser.add_argument("--phase", choices=("aa", "ab"), required=True)
    parser.add_argument("--contract", type=Path, required=True)
    args = parser.parse_args(argv)
    contract = controller.read_contract(args.contract)
    controller.execution_guard(contract)
    require(os.environ.get("GITHUB_ACTIONS") == "true" and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted",
            "This frozen supplement authorizes a hosted runner only")
    args.output = args.output.resolve()
    require(not args.output.exists() and not args.output.is_relative_to(HERE), "Use a new external output")
    require(args.cpus and set(args.cpus) <= os.sched_getaffinity(0), "Unavailable CPU set")
    roles = [entry.split("=", 1) for entry in args.role]
    require([role for role, _ in roles] == ["control", "candidate"], "Expected the two ordered roles")
    manifests = {role: Path(path).resolve() for role, path in roles}
    bindings = {role: verify_build(path, contract["baseline" if role == "control" or args.phase == "aa" else "candidate"], contract)
                for role, path in manifests.items()}
    surface = "mechanism-native" if args.workload == "topk-cow-wide-borrowed" else "mechanism-owned"
    schedule = [[block, role, [surface, "memory", args.workload]]
                for block, pair in enumerate(contract["schedule_per_cell"]) for role in pair]
    args.output.mkdir(parents=True)
    save(args.output / "plan.json", {"schema": "pr158.session-g.topk-cow.mechanism-plan.v1",
        "arguments": {"phase": args.phase, "cpus": args.cpus, "workload": args.workload},
        "contract_sha256": sha(args.contract), "schedule": schedule,
        "manifests": {role: {"path": str(path), **receipt(path)} for role, path in manifests.items()},
        "bindings": bindings, "runner_sha256": sha(Path(__file__)),
        "shared_runner_sha256": sha(HERE / "run.py"), "helper_sha256": sha(HERE / "../pr158_performance/run.py"),
        "supplemental_only": True})
    rows = []
    try:
        with (args.output / "runs.jsonl").open("w") as raw:
            for ordinal, (block, role, _) in enumerate(schedule):
                row = one(args, contract, role, manifests[role], bindings[role], surface, block, ordinal)
                rows.append(row)
                raw.write(json.dumps(row) + "\n"); raw.flush()
                save(args.output / "summary.json", shared.summarize(rows, ["control", "candidate"]))
    except BaseException as error:
        save(args.output / "failure.json", {"status": "failed_preserved", "completed_rows": len(rows),
            "error_type": type(error).__name__, "message": str(error), "traceback": traceback.format_exc()})
        raise
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
