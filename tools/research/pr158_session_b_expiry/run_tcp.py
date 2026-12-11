#!/usr/bin/env python3
"""Pair actual TCP measurements from frozen complete default-service builds.

Each cell starts tcp_probe.py for exactly one cardinality. The common Rust
wire driver measures every batch; Python owns setup, full final-state checks,
and Write/Sync ACK-then-SIGKILL/reopen checks. --pipeline counts workload cycles
(POP + restoration is two commands; LRANGE/LINDEX is one). Limited-duration,
WAL-capped and fewer-than-100-sample cells remain in every descriptive summary.
Identical server ELFs are labeled A/A; no subtraction or acceptance rule runs.
"""

import argparse
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import random
import signal
import statistics
import subprocess
import sys
import time
import traceback


HERE = Path(__file__).resolve().parent
RELEASE = {"CARGO_PROFILE_RELEASE_" + key: value for key, value in {
    "OPT_LEVEL": "3", "LTO": "off", "DEBUG": "0", "CODEGEN_UNITS": "128"}.items()}
CORE_FEATURES = sorted(("fixed-clock", "json", "key-watch", "persistence",
                        "probabilistic", "search", "timeseries", "vector"))
SERVICE_FEATURES = sorted(("default", "probabilistic", "sentinel", "timeseries", "vector"))
SOURCE_FILES = ("run_tcp.py", "tcp_probe.py", "wire_measure.py", "wire_probe.rs")
NOTES = (
    "Measured client work runs in one common Rust wire ELF. P99 is the whole-pipeline "
    "closed-loop histogram upper bound, including exact response-byte checks; it is not "
    "per-command or open-loop latency. Cap-reached, duration-unmet or fewer-than-100-sample "
    "cells do not establish reliable tail latency; all are retained in ratios. Other cells "
    "are not automatically evidence of reliable tails or server saturation. Server CPU "
    "uses live ready/finished barriers and includes boundary overhead. Steal ticks bracket "
    "the complete cell, including setup and reopen. Write/Sync reopen "
    "checks establish ACK-then-process-crash recovery, not a power-loss experiment. "
    "A/A is labeled separately without subtraction; no automatic accept/reject decision."
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def finite_number(text):
    number = float(text)
    require(math.isfinite(number), f"non-finite JSON number: {text}")
    return number


def read_json(path):
    source = Path(path).read_bytes()
    return json.loads(source, parse_float=finite_number, parse_constant=finite_number), source


def relative_path(raw, manifest):
    path = Path(raw)
    return (path if path.is_absolute() else manifest.parent / path).resolve()


def load_service(path):
    path = path.resolve()
    data, source = read_json(path)
    require(data.get("complete") is True and data.get("sources_unchanged") is True
            and data.get("exit_code") == 0, f"incomplete build: {path}")
    command = data["command"]
    require("build" in command and "--release" in command
            and command[command.index("-p") + 1] == "nazo-state-server"
            and command[command.index("--bin") + 1] == "nazo-state-server"
            and not any(value in command for value in ("--no-default-features", "--features", "--all-features")),
            f"expected build.py complete default service: {path}")
    release = {key: value for key, value in data["environment"].items()
               if key.startswith("CARGO_PROFILE_RELEASE_")}
    require(release == RELEASE, f"unexpected bounded release environment: {path}")
    actual = {}
    for label, name, kind, features in (
        ("core", "nazo_state", "lib", CORE_FEATURES),
        ("service", "nazo_state_server", "lib", SERVICE_FEATURES),
        ("server", "nazo-state-server", "bin", SERVICE_FEATURES),
    ):
        items = [item for item in data["artifacts"] if item["target"]["name"] == name
                 and kind in item["target"]["kind"]]
        require(len(items) == 1, f"expected one {label} artifact: {path}")
        item = items[0]
        require(sorted(item["features"]) == features, f"incomplete actual {label} features: {path}")
        profile = item["profile"]
        require(profile.get("opt_level") == "3" and profile.get("debuginfo") == 0
                and profile.get("debug_assertions") is False and profile.get("test") is False,
                f"unexpected actual {label} profile: {path}")
        actual[label] = {"features": sorted(item["features"]), "profile": profile}
    require(sorted(data["core_rlib"]["features"]) == actual["core"]["features"],
            f"core feature receipt disagrees: {path}")
    if "service_rlib" in data:
        require(sorted(data["service_rlib"]["features"]) == actual["service"]["features"],
                f"service feature receipt disagrees: {path}")
    binary = relative_path(data["server"]["path"], path)
    require(sha(binary) == data["server"]["sha256"], f"server SHA differs: {binary}")
    return {
        "manifest_path": str(path), "manifest_sha256": hashlib.sha256(source).hexdigest(),
        "server": str(binary), "server_sha256": data["server"]["sha256"],
        "source_head": data["head"], "source_head_tree": data["head_tree"],
        "source_diff_sha256": data["source_diff_sha256"],
        "source_files_sha256": digest(data["source_sha256"]),
        "clock_tool_observation": data.get("clock_tool_observation"), "rustc": data["rustc"],
        "release_environment": release, "actual_artifacts": actual,
        "build_command": command, "core_rlib_sha256": data["core_rlib"]["sha256"],
        "service_rlib_sha256": data.get("service_rlib", {}).get("sha256"),
    }, source


def load_wire(binary, manifest, rustc, observed_source_sha):
    binary = binary.resolve(strict=True)
    identity = {"binary": str(binary), "binary_sha256": sha(binary),
                "observed_source_sha256": observed_source_sha,
                "compiled_source_anchored": False, "build_receipt": None}
    if manifest is None:
        identity["provenance_note"] = "Common ELF is frozen; adjacent source is an observation, not proof of its compiler input."
        return identity, None
    manifest = manifest.resolve()
    data, source = read_json(manifest)
    require(data.get("complete") is True and data.get("exit_code") == 0,
            f"incomplete wire carrier build: {manifest}")
    require(data["rustc"] == rustc, "wire and service rustc versions differ")
    frozen = data["wire_driver"]
    require(frozen.get("exit_code") == 0 and frozen.get("source_unchanged") is True,
            "wire build failed or its source changed during compilation")
    require(relative_path(frozen["path"], manifest) == binary
            and frozen["sha256"] == identity["binary_sha256"], "wire path/SHA differs from receipt")
    command = frozen["command"]
    codegen = sorted(command[i + 1] for i, value in enumerate(command) if value == "-C")
    require(codegen == sorted(("opt-level=3", "lto=off", "debuginfo=0", "codegen-units=128"))
            and [value for value in command if value.startswith("--edition=")] == ["--edition=2024"]
            and len(command) == 13 and command[-2] == "-o"
            and relative_path(command[-1], manifest) == binary, "unexpected wire compiler command")
    compiled_source = relative_path(command[-3], manifest)
    require(sha(compiled_source) == frozen["source_sha256"] == observed_source_sha,
            "wire compiled source differs from the common current driver source")
    identity.update(compiled_source_anchored=True, build_receipt=frozen,
                    manifest_path=str(manifest), manifest_sha256=hashlib.sha256(source).hexdigest(),
                    rustc=data["rustc"], clock_tool_observation=data.get("clock_tool_observation"))
    return identity, source


def cases_for(suite, mode):
    def case(workload, cardinality, large=32768):
        suffix = f"-large{large}" if "skip" in workload else ""
        return {"id": f"{workload}-k{cardinality}{suffix}", "workload": workload,
                "cardinality": cardinality, "large_bytes": large}

    if suite == "expiry":
        return [case(name, 8) for name in ("expiry_miss_stale", "expiry_miss_plain", "expiry_hit_permanent", "expiry_hit_ttl", "expiry_mixed", "expiry_many")]
    memory = mode == "memory"
    if suite == "pop":
        return ([case(name, n) for name in ("pop_min", "pop_max")
                 for n in ((1, 8, 128, 4096) if memory else (8, 128))]
                + [case("pop_zero", n) for n in ((128, 4096) if memory else (128,))])
    cards = (8, 128) if memory else (128,)
    ordinary = ("list_range",) if suite == "list" else ("lindex_front", "lindex_back", "lindex_middle")
    sizes = (32768, 524288) if memory or suite == "list" else (524288,)
    prefix = "list" if suite == "list" else "lindex"
    return ([case(name, n) for name in ordinary for n in cards]
            + [case(prefix + "_skip_" + side, n, size)
               for side in ("left", "right") for n in cards for size in sizes])


def cpu_stat(cpus):
    wanted = {"cpu", *(f"cpu{cpu}" for cpu in cpus)}
    found = {}
    for line in Path("/proc/stat").read_text().splitlines():
        words = line.split()
        if words and words[0] in wanted:
            found[words[0]] = {"steal_ticks": int(words[8]), "raw": line}
    require(found.keys() == wanted, "missing selected CPU in /proc/stat")
    return found


def interrupt_on_sigterm(signum, _frame):
    # The probe has a separate session. Turn external termination into the
    # same exception path as Ctrl-C so run_process kills its whole group.
    raise KeyboardInterrupt(f"received signal {signum} (SIGTERM)")


def run_process(command, stdout, stderr, timeout):
    with stdout.open("xb") as out, stderr.open("xb") as err:
        child = None
        try:
            child = subprocess.Popen(command, stdout=out, stderr=err, start_new_session=True)
            code = child.wait(timeout=timeout)
            if code != 0:
                # An externally killed probe cannot run its own finally blocks;
                # the session may still contain its server or wire driver.
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            return code
        except BaseException:
            if child is not None:
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                child.wait()
            raise


def validate_cell(raw, case, build, wire, sources, args, storage):
    wanted = {"status": "passed", "kind": "performance", "mode": args.mode, "protocol": 2,
              "case": case["workload"], "cardinality": case["cardinality"],
              "server_sha256": build["server_sha256"], "driver_sha256": sources["tcp_probe.py"],
              "driver_mode": "rust_wire", "wire_driver_used": True,
              "wire_driver_sha256": wire["binary_sha256"], "wire_binary_sha256": wire["binary_sha256"],
              "wire_adapter_sha256": sources["wire_measure.py"], "wire_source_sha256": sources["wire_probe.rs"],
              "wire_driver_debug_assertions": False, "wire_driver_cpus": [args.client_cpu],
              "client_cpus": [args.client_cpu], "server_cpus": [args.server_cpu],
              "connection_limit": args.connection_limit, "batch_cycles": args.pipeline,
              "warmup_batches": args.warmup_batches, "wire_duration_ms": math.ceil(args.duration * 1000),
              "final_state_verified": True, "reopen_verified": args.mode != "memory",
              "all_response_bytes_verified": True, "latency_bound": "histogram_upper",
              "histogram_is_upper_bounds": True, "minimum_batches_enforced": False}
    for key, value in wanted.items():
        require(raw.get(key) is value if type(value) is bool else raw.get(key) == value,
                f"probe contract differs: {key}")
    argv = raw["server_argv"]
    require(Path(argv[0]).resolve() == Path(build["server"])
            and argv[1:3] == ["127.0.0.1:0", str(args.connection_limit)], "actual server argv differs")
    if args.mode == "memory":
        require(len(argv) == 3, "memory run supplied a durable storage argument")
    else:
        require(len(argv) == 5 and argv[-1] == args.mode
                and Path(argv[3]).resolve().is_relative_to(storage.resolve()), "actual durable server mode differs")
        require(raw.get("reopen_kind") == "SIGKILL after ACK then native reopen", "missing acknowledged reopen check")
    commands_per_cycle = 2 if case["workload"].startswith("pop_") or case["workload"] == "expiry_mixed" else 1
    require(raw.get("commands_per_cycle") == commands_per_cycle
            and raw.get("commands_per_batch") == args.pipeline * commands_per_cycle,
            "pipeline cycle/command accounting differs")
    if case["workload"].startswith(("list_", "lindex_")):
        require(raw.get("range_count") == 1 and raw.get("large_bytes") == (
            case["large_bytes"] if "skip" in case["workload"] else None), "list fixture differs")
    if case["workload"].startswith("expiry_"):
        require(raw.get("ttl_read_fixture") is True and raw.get("timed_writes") == 0
                and raw.get("hint_coverage_verified") is False, "TTL read fixture contract differs")
    samples = raw.get("sample_count")
    require(type(samples) is int and samples > 0 and raw.get("batches") == samples, "invalid sample accounting")
    require(raw.get("p99_resolution_limited") is (samples < 100), "P99 sample flag disagrees")
    for field in ("duration_target_met", "batch_cap_reached"):
        require(type(raw.get(field)) is bool, f"missing {field}")
    receipt = raw["wire_receipt_summary"]
    require(receipt.get("status") == "success" and receipt.get("returncode") == 0
            and receipt.get("binary_sha256") == wire["binary_sha256"], "wire receipt does not confirm success")
    return (["batch_cap_reached"] if raw["batch_cap_reached"] else []) + (
        ["duration_target_not_met"] if not raw["duration_target_met"] else []) + (
        ["fewer_than_100_batches"] if samples < 100 else [])


def summarize(rows, cases):
    metrics = ("commands_per_second", "batch_p99_upper_us", "server_cpu_ns_per_command",
               "server_memory.rss_kib", "server_memory.pss_kib")
    summaries = []
    for case in cases:
        blocks = {}
        for row in rows:
            if row["case"] == case["id"]:
                blocks.setdefault(row["block"], {})[row["arm"]] = row
        summary = {"case": case["id"], "metrics": {}}
        for metric in metrics:
            ratios, pairs = [], []
            directions = {"candidate_lower": 0, "equal": 0, "candidate_higher": 0, "missing": 0}
            for block, pair in sorted(blocks.items()):
                values = []
                for arm in ("parent", "candidate"):
                    value = pair[arm]["raw"]
                    for key in metric.split("."):
                        value = value.get(key) if isinstance(value, dict) else None
                    values.append(value)
                parent, candidate = values
                ratio = None
                if all(type(value) in (int, float) and math.isfinite(value) for value in values):
                    directions["equal" if candidate == parent else
                               "candidate_lower" if candidate < parent else "candidate_higher"] += 1
                    if parent > 0:
                        ratio = candidate / parent
                        ratios.append(ratio)
                else:
                    directions["missing"] += 1
                pairs.append({"block": block, "parent": parent, "candidate": candidate, "ratio": ratio,
                              "tail_limitations": {arm: pair[arm]["tail_limitations"] for arm in pair}})
            summary["metrics"][metric] = {
                "ratio_definition": "candidate / parent; zero parent has null ratio; no cells excluded",
                "median_ratio": statistics.median(ratios) if ratios else None,
                "min_ratio": min(ratios) if ratios else None, "max_ratio": max(ratios) if ratios else None,
                "valid_ratios": len(ratios), "direction_counts": directions, "pairs": pairs}
        summaries.append(summary)
    return summaries


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--parent", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--wire-driver", type=Path, required=True)
    parser.add_argument("--wire-manifest", type=Path, help="build.py wire receipt; carrier may be a test build")
    parser.add_argument("--suite", choices=("pop", "list", "lindex", "expiry"), required=True)
    parser.add_argument("--mode", choices=("memory", "write", "sync"), required=True)
    parser.add_argument("--workloads", nargs="+", help="exact tcp_probe case names or expanded case IDs")
    parser.add_argument("--cardinality", type=int, nargs="+", choices=(1, 8, 128, 4096))
    parser.add_argument("--rounds", type=int, choices=(4, 6), default=6)
    parser.add_argument("--duration", type=float, default=.4)
    parser.add_argument("--pipeline", type=int, default=16, help="cycles per wire batch, not commands")
    parser.add_argument("--server-cpu", type=int, default=0)
    parser.add_argument("--client-cpu", type=int, default=8)
    parser.add_argument("--actual-time", required=True, help="actual UTC clock-tool observation")
    parser.add_argument("--lock", type=Path, required=True, help="global shared heavy.lock")
    parser.add_argument("--out", type=Path, required=True, help="new output directory; never overwritten")
    parser.add_argument("--seed", type=int, default=158)
    parser.add_argument("--max-wal-mib", type=int, default=128)
    parser.add_argument("--max-batches", type=int, default=100000)
    parser.add_argument("--warmup-batches", type=int, default=2)
    parser.add_argument("--connection-limit", type=int, default=64)
    parser.add_argument("--timeout", type=float, default=300, help="whole-cell deadline including setup/reopen")
    args = parser.parse_args()
    args.out = args.out.resolve()
    args.lock.parent.mkdir(parents=True, exist_ok=True)
    with args.lock.open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print(json.dumps({"status": "busy", "lock": str(args.lock.resolve())}), flush=True)
            return 75
        args.out.mkdir(parents=True, exist_ok=False)
        with (args.out / "run.jsonl").open("x", encoding="utf8") as output:
            def emit(row):
                output.write(json.dumps(row, sort_keys=True, allow_nan=False) + "\n")
                output.flush()

            context = {"phase": "validation", "stdout": "", "stderr": "",
                       "clock_tool_observation": args.actual_time}
            try:
                signal.signal(signal.SIGTERM, interrupt_on_sigterm)
                require(math.isfinite(args.duration) and args.duration > 0
                        and math.isfinite(args.timeout) and args.timeout > 0, "invalid duration/timeout")
                require(min(args.pipeline, args.max_batches, args.max_wal_mib, args.connection_limit) > 0
                        and args.warmup_batches >= 0, "invalid pipeline/budget/warmup")
                cpus = {args.server_cpu, args.client_cpu}
                require(len(cpus) == 2 and cpus <= os.sched_getaffinity(0), "CPUs overlap or are unavailable")
                builds = {}
                for arm, path in (("parent", args.parent), ("candidate", args.candidate)):
                    builds[arm], manifest_bytes = load_service(path)
                    (args.out / (arm + ".manifest.json")).write_bytes(manifest_bytes)
                for field in ("rustc", "release_environment", "actual_artifacts"):
                    require(builds["parent"][field] == builds["candidate"][field], f"build contract differs: {field}")
                sources = {name: sha(HERE / name) for name in SOURCE_FILES}
                wire, wire_manifest = load_wire(args.wire_driver, args.wire_manifest,
                                                builds["parent"]["rustc"], sources["wire_probe.rs"])
                if wire_manifest is not None:
                    (args.out / "wire.manifest.json").write_bytes(wire_manifest)
                cases = cases_for(args.suite, args.mode)
                if args.workloads:
                    names = {case[field] for case in cases for field in ("id", "workload")}
                    require(set(args.workloads) <= names, "unknown --workloads selector for this suite/mode")
                    cases = [case for case in cases if case["id"] in args.workloads or case["workload"] in args.workloads]
                if args.cardinality:
                    cases = [case for case in cases if case["cardinality"] in args.cardinality]
                require(bool(cases), "filters selected no cases")
                same_elf = builds["parent"]["server_sha256"] == builds["candidate"]["server_sha256"]
                rng, plan = random.Random(args.seed), []
                for block in range(args.rounds):
                    indices = list(range(len(cases)))
                    rng.shuffle(indices)
                    plan.append([(i, ["parent", "candidate"] if (block + i) % 2 == 0
                                  else ["candidate", "parent"]) for i in indices])
                header = {"kind": "plan", "schema": "pr158-session-b-tcp-paired-v1",
                          "suite": args.suite, "mode": args.mode, "rounds": args.rounds, "seed": args.seed,
                          "duration_seconds": args.duration, "pipeline_cycles": args.pipeline,
                          "server_cpu": args.server_cpu, "client_cpu": args.client_cpu,
                          "max_wal_mib": args.max_wal_mib, "max_batches": args.max_batches,
                          "warmup_batches": args.warmup_batches, "connection_limit": args.connection_limit,
                          "clock_tool_observation": args.actual_time, "execution_wall_time_start": time.time(),
                          "boot_id": Path("/proc/sys/kernel/random/boot_id").read_text().strip(),
                          "clock_ticks_per_second": os.sysconf("SC_CLK_TCK"), "python": sys.version,
                          "lock": str(args.lock.resolve()), "same_elf_aa": same_elf,
                          "builds": builds, "wire": wire, "source_sha256": sources,
                          "cases": cases, "plan": plan, "notes": NOTES}
                emit(header)
                print(json.dumps({"status": "running", "suite": args.suite, "mode": args.mode,
                                  "cells": args.rounds * len(cases) * 2}), flush=True)
                rows = []
                for block, schedule in enumerate(plan):
                    for scenario_position, (case_index, order) in enumerate(schedule):
                        case = cases[case_index]
                        pair = {}
                        for position, arm in enumerate(order):
                            build = builds[arm]
                            cell = args.out / "cells" / f"{block:02d}-{scenario_position:02d}-{arm}-{case['id']}"
                            raw_path, stdout, stderr = (cell / name for name in ("raw.jsonl", "stdout.log", "stderr.log"))
                            storage = cell / "stores"
                            command = [sys.executable, str(HERE / "tcp_probe.py"), "--server", build["server"],
                                       "--wire-driver", wire["binary"], "--out", str(raw_path), "--mode", args.mode,
                                       "--case", case["workload"], "--cardinality", str(case["cardinality"]),
                                       "--duration", str(args.duration), "--batch-cycles", str(args.pipeline),
                                       "--warmup-batches", str(args.warmup_batches), "--max-batches", str(args.max_batches),
                                       "--max-wal-mib", str(args.max_wal_mib), "--server-cpus", str(args.server_cpu),
                                       "--client-cpus", str(args.client_cpu), "--connection-limit", str(args.connection_limit),
                                       "--large-bytes", str(case["large_bytes"]), "--range-count", "1", "--protocol", "2",
                                       "--storage", str(storage)]
                            context = {"phase": "probe", "block": block, "case": case["id"], "arm": arm,
                                       "pair_order": order, "position": position, "command": command,
                                       "same_elf_aa": same_elf, "server_elf_sha256": build["server_sha256"],
                                       "wire_elf_sha256": wire["binary_sha256"], "manifest_sha256": build["manifest_sha256"],
                                       **{key: build[key] for key in ("source_head", "source_head_tree", "source_diff_sha256", "source_files_sha256")},
                                       "clock_tool_observation": args.actual_time, "execution_wall_time_start": time.time(),
                                       "raw_path": str(raw_path), "stdout_path": str(stdout), "stderr_path": str(stderr),
                                       "stdout": "", "stderr": "", "raw_jsonl": ""}
                            cell.mkdir(parents=True)
                            require({name: sha(HERE / name) for name in SOURCE_FILES} == sources, "common driver source changed")
                            context["proc_stat_before"] = cpu_stat(cpus)
                            started = time.monotonic()
                            try:
                                context["exit_code"] = run_process(command, stdout, stderr, args.timeout)
                            finally:
                                context["execution_seconds"] = time.monotonic() - started
                                for field, path in (("stdout", stdout), ("stderr", stderr), ("raw_jsonl", raw_path)):
                                    context[field] = path.read_text(errors="replace") if path.exists() else ""
                                try:
                                    context["proc_stat_after"] = cpu_stat(cpus)
                                except Exception as error:
                                    context["proc_stat_after_error"] = repr(error)
                            raw_rows = [json.loads(line, parse_float=finite_number, parse_constant=finite_number)
                                        for line in context["raw_jsonl"].splitlines() if line.strip()]
                            context["raw_rows"] = raw_rows
                            require(context["exit_code"] == 0, f"tcp_probe exited {context['exit_code']}")
                            require(len(raw_rows) == 1, "single-cardinality invocation must produce exactly one result")
                            context["raw"] = raw_rows[0]
                            limitations = validate_cell(context["raw"], case, build, wire, sources, args, storage)
                            require("proc_stat_after" in context, "missing after-run /proc/stat")
                            context.update(kind="measurement", status="passed", final_state_verified=True,
                                           tail_limitations=limitations, steal_delta_ticks={
                                               cpu: after["steal_ticks"] - context["proc_stat_before"][cpu]["steal_ticks"]
                                               for cpu, after in context["proc_stat_after"].items()})
                            emit(context)
                            rows.append(context)
                            pair[arm] = context
                            print(json.dumps({"status": "cell", "done": len(rows), "block": block,
                                              "case": case["id"], "arm": arm, "tail_limitations": limitations}), flush=True)
                        context = {"phase": "pair_validation", "block": block, "case": case["id"], "stdout": "", "stderr": ""}
                        for field in ("wire_request_sha256", "wire_response_sha256", "commands_per_batch"):
                            require(pair["parent"]["raw"][field] == pair["candidate"]["raw"][field], f"paired wire fixture differs: {field}")
                context = {"phase": "summary", "stdout": "", "stderr": ""}
                summary = {"schema": header["schema"], "suite": args.suite, "mode": args.mode,
                           "source_jsonl": str(args.out / "run.jsonl"), "same_elf_aa": same_elf,
                           "completed_cells": len(rows), "limited_tail_cells": sum(bool(row["tail_limitations"]) for row in rows),
                           "cases": summarize(rows, cases), "notes": NOTES}
                with (args.out / "summary.json").open("x", encoding="utf8") as stream:
                    json.dump(summary, stream, indent=2, allow_nan=False)
                    stream.write("\n")
                emit({"kind": "complete", "status": "passed", "cells": len(rows), "summary": str(args.out / "summary.json")})
                print(json.dumps({"status": "complete", "cells": len(rows), "out": str(args.out)}), flush=True)
                return 0
            except (Exception, KeyboardInterrupt) as error:
                context.update(kind="failure", status="failed", error=repr(error), traceback=traceback.format_exc())
                emit(context)
                print(json.dumps({"status": "failed", "phase": context["phase"], "error": repr(error)}), flush=True)
                return 1


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except OSError as error:
        print(json.dumps({"kind": "failure", "status": "failed", "phase": "output_or_lock",
                          "error": repr(error), "stdout": "", "stderr": ""}), file=sys.stderr, flush=True)
        raise SystemExit(1)
