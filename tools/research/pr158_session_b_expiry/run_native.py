#!/usr/bin/env python3
"""Run immediately paired Native probes from two frozen build.py manifests.

An identical manifest may occupy both roles for A/A. Ratios are descriptive;
there is no A/A subtraction, outlier removal or automatic acceptance decision.
Allocation diagnostics always use their separate ELF, one round and 200 ms.
The JSONL is created exclusively and preserves every completed cell and failure.
"""

import argparse
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import random
import statistics
import subprocess
import sys
import time
import traceback


DRIVERS = ("native-probe", "native-alloc-probe")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


def finite_json_number(text):
    value = float(text)
    require(math.isfinite(value), f"non-finite JSON number: {text}")
    return value


def driver_flags(command):
    return {
        "codegen": sorted(command[i + 1] for i, value in enumerate(command) if value == "-C"),
        "cfg": sorted(command[i + 1] for i, value in enumerate(command) if value == "--cfg"),
        "edition": [value for value in command if value.startswith("--edition=")],
    }


def load_manifest(path):
    path = path.resolve()
    data = json.loads(path.read_text())
    require(data.get("complete") is True and data.get("sources_unchanged") is True
            and data.get("exit_code") == 0, f"incomplete build: {path}")
    require("--release" in data["command"], f"not a release build: {path}")
    release = {k: v for k, v in data["environment"].items()
               if k.startswith("CARGO_PROFILE_RELEASE_")}
    expected = {"OPT_LEVEL": "3", "LTO": "off", "DEBUG": "0", "CODEGEN_UNITS": "128"}
    require(all(release.get("CARGO_PROFILE_RELEASE_" + key) == value
                for key, value in expected.items()), f"unexpected build.py release profile: {path}")
    core = [item for item in data["artifacts"] if item["target"]["name"] == "nazo_state"
            and "lib" in item["target"]["kind"]]
    require(len(core) == 1, f"expected one actual core library artifact: {path}")
    core = core[0]
    features = sorted(core["features"])
    require(features == sorted(data["core_rlib"]["features"]), f"core features disagree: {path}")
    require(core["profile"].get("test") is False
            and core["profile"].get("opt_level") == "3"
            and core["profile"].get("debug_assertions") is False,
            f"unexpected actual core profile: {path}")
    source_sha = data.get("driver_source_sha256")
    require(isinstance(source_sha, str) and len(source_sha) == 64,
            f"missing frozen driver source SHA: {path}")
    drivers = {}
    for name in DRIVERS:
        frozen = data["drivers"][name]
        binary = Path(frozen["path"])
        binary = binary if binary.is_absolute() else path.parent / binary
        require(frozen.get("exit_code") == 0 and sha(binary) == frozen["sha256"],
                f"driver SHA or build failure: {binary}")
        flags = driver_flags(frozen["command"])
        require(flags["codegen"] == sorted(["opt-level=3", "lto=off", "debuginfo=0", "codegen-units=128"])
                and flags["edition"] == ["--edition=2024"]
                and flags["cfg"] == (["allocation_probe"] if name == DRIVERS[1] else []),
                f"unexpected driver profile: {binary}")
        drivers[name] = {"path": str(binary.resolve()), "sha256": frozen["sha256"], "flags": flags}
    return {
        "manifest_path": str(path), "manifest_sha256": sha(path),
        "source_head": data["head"], "source_head_tree": data["head_tree"],
        "source_diff_sha256": data["source_diff_sha256"],
        "source_files_sha256": digest(data["source_sha256"]),
        "clock_tool_observation": data.get("clock_tool_observation"),
        "rustc": data["rustc"], "release_environment": release,
        "core_features": features, "core_profile": core["profile"],
        "core_rlib_sha256": data["core_rlib"]["sha256"],
        "driver_source_sha256": source_sha, "drivers": drivers,
    }


def cases_for(suite):
    def case(workload, cardinality, large=32768):
        return {"id": f"{workload}-k{cardinality}-large{large}", "workload": workload,
                "cardinality": cardinality, "large_bytes": large,
                "n": 0 if workload == "zpop-zero" else 1, "batch": 16}

    if suite == "expiry":
        return [{**case(name, 64), "shards": 1} for name in (
            "expiry-miss-ttl", "expiry-miss-plain", "expiry-hit-permanent",
            "expiry-hit-ttl", "expiry-mixed50", "expiry-many", "expiry-miss-long", "expiry-hit-ttl-long")]
    if suite == "pop":
        return ([case(w, n) for w in ("zpop-min", "zpop-max") for n in (1, 8, 128, 4096)]
                + [case("zpop-zero", n) for n in (1, 128, 4096)])
    if suite in ("list", "list-current"):
        cases = ([case(w, n) for w in ("range", "lindex-front", "lindex-back", "lindex-middle")
                  for n in (8, 128)]
                 + [case(w + "-skip-" + side, n, size) for w in ("range", "lindex")
                    for side in ("left", "right") for n in (8, 128) for size in (32768, 524288)])
        return [c for c in cases if c["workload"].startswith("range")] if suite == "list-current" else cases
    if suite == "control":
        return [case(w, 8 if w == "queue8" else 64) for w in ("queue8", "get", "set", "mixed50")]
    if suite == "list-owned":
        return ([case(w, n) for w in ("lindex-front", "lindex-back", "lindex-middle")
                 for n in (8, 128)]
                + [case("lindex-wrapped", n, size) for n in (8, 128)
                   for size in (32768, 524288)])
    if suite == "allocation":
        return cases_for("expiry")
    return [case("zpop-min", 1), case("zpop-min", 4096), case("zpop-max", 4096),
            case("zpop-zero", 4096), case("range", 128), case("lindex-middle", 128),
            case("lindex-front", 8), case("lindex-back", 8),
            case("lindex-wrapped", 128, 32768), case("lindex-wrapped", 128, 524288),
            case("range-skip-left", 128, 524288), case("lindex-skip-right", 128, 524288),
            case("queue8", 8), case("mixed50", 64)]


def cpu_stat(cpu):
    wanted = {"cpu", f"cpu{cpu}"}
    result = {}
    for line in Path("/proc/stat").read_text().splitlines():
        words = line.split()
        if words and words[0] in wanted:
            result[words[0]] = {"steal_ticks": int(words[8]), "raw": line}
    require(result.keys() == wanted, "missing selected CPU in /proc/stat")
    return result


def summarize(rows, cases, allocation):
    metrics = (["alloc_calls_per_cycle", "realloc_calls_per_cycle", "requested_bytes_per_cycle"]
               if allocation else ["commands_per_second", "batch_p99_upper_ns", "cpu_ns_per_command", "rss_kib_after"])
    result = []
    for case in cases:
        blocks = {}
        for row in rows:
            if row["case"] == case["id"]:
                raw = row["raw"]["allocations"] if allocation else row["raw"]
                blocks.setdefault(row["block"], {})[row["arm"]] = raw
        record = {"case": case["id"], "metrics": {},
                  "limited_p99_cells": [
                      {"block": row["block"], "arm": row["arm"],
                       "latency_samples": row["raw"]["latency_samples"]}
                      for row in rows if row["case"] == case["id"]
                      and row["raw"]["latency_samples"] < 100]}
        for metric in metrics:
            pairs, ratios = [], []
            directions = {"candidate_lower": 0, "equal": 0, "candidate_higher": 0, "missing": 0}
            for block, pair in sorted(blocks.items()):
                parent, candidate = pair["parent"].get(metric), pair["candidate"].get(metric)
                ratio = None
                if all(isinstance(x, (int, float)) and math.isfinite(x) for x in (parent, candidate)):
                    directions["equal" if candidate == parent else
                               "candidate_lower" if candidate < parent else "candidate_higher"] += 1
                    if parent > 0:
                        ratio = candidate / parent
                        ratios.append(ratio)
                else:
                    directions["missing"] += 1
                pairs.append({"block": block, "parent": parent, "candidate": candidate, "ratio": ratio})
            record["metrics"][metric] = {
                "ratio_definition": "candidate / parent; zero parent has null ratio",
                "median_ratio": statistics.median(ratios) if ratios else None,
                "min_ratio": min(ratios) if ratios else None,
                "max_ratio": max(ratios) if ratios else None,
                "valid_ratios": len(ratios), "direction_counts": directions, "pairs": pairs,
            }
        result.append(record)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--parent", type=Path, required=True, help="parent build.py manifest.json")
    parser.add_argument("--candidate", type=Path, required=True, help="candidate or identical A/A manifest.json")
    parser.add_argument("--suite", choices=("pop", "list", "list-current", "list-owned", "control", "allocation", "expiry"), required=True,
                        help="list has 24 LRANGE/LINDEX cases; list-current has 10 LRANGE cases")
    parser.add_argument("--workloads", nargs="+", help="optional exact workload names within the selected suite")
    parser.add_argument("--rounds", type=int, choices=(4, 5, 6), default=6,
                        help="performance rounds; allocation always uses one round")
    parser.add_argument("--duration-ms", type=int, default=400,
                        help="performance duration; allocation always uses 200 ms")
    parser.add_argument("--cpu", type=int, default=0)
    parser.add_argument("--batch", type=int, default=16,
                        help="complete cycles per latency sample; 1 reports single-cycle latency")
    parser.add_argument("--actual-time", required=True,
                        help="fresh UTC clock-tool observation; host wall time is recorded separately")
    parser.add_argument("--seed", type=int, default=158)
    parser.add_argument("--timeout", type=float, default=60)
    parser.add_argument("--lock", type=Path, required=True, help="shared compiler/benchmark resource lock")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--summary", type=Path, help="default: OUT stem + .summary.json")
    args = parser.parse_args()
    args.lock.parent.mkdir(parents=True, exist_ok=True)
    with args.lock.open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print(json.dumps({"status": "busy", "lock": str(args.lock.resolve())}), flush=True)
            return 75
        args.out.parent.mkdir(parents=True, exist_ok=True)
        with args.out.open("x", encoding="utf8") as output:
            def emit(row):
                output.write(json.dumps(row, sort_keys=True, allow_nan=False) + "\n")
                output.flush()

            context = {"phase": "validation", "stdout": "", "stderr": ""}
            try:
                require(1 <= args.duration_ms <= 10000 and args.timeout > 0
                        and 1 <= args.batch <= 65536, "invalid duration/timeout/batch")
                require(args.cpu in os.sched_getaffinity(0), "requested CPU is outside available affinity")
                builds = {"parent": load_manifest(args.parent), "candidate": load_manifest(args.candidate)}
                for key in ("rustc", "release_environment", "core_features", "core_profile", "driver_source_sha256"):
                    require(builds["parent"][key] == builds["candidate"][key], f"build contract differs: {key}")
                for name in DRIVERS:
                    require(builds["parent"]["drivers"][name]["flags"] == builds["candidate"]["drivers"][name]["flags"],
                            f"driver flags differ: {name}")
                summary_path = args.summary or args.out.with_suffix(".summary.json")
                require(not summary_path.exists(), f"summary already exists: {summary_path}")
                allocation = args.suite == "allocation"
                rounds, duration = (1, 200) if allocation else (args.rounds, args.duration_ms)
                driver_name = DRIVERS[1 if allocation else 0]
                cases = cases_for(args.suite)
                for case in cases:
                    case["batch"] = args.batch
                if args.workloads:
                    names = {case["workload"] for case in cases}
                    require(set(args.workloads) <= names, "--workloads contains names outside this suite")
                    cases = [case for case in cases if case["workload"] in args.workloads]
                same_elf_aa = builds["parent"]["drivers"][driver_name]["sha256"] == builds["candidate"]["drivers"][driver_name]["sha256"]
                rng, plan = random.Random(args.seed), []
                for block in range(rounds):
                    indices = list(range(len(cases)))
                    rng.shuffle(indices)
                    plan.append([(i, ["parent", "candidate"] if (block + i) % 2 == 0
                                  else ["candidate", "parent"]) for i in indices])
                header = {"kind": "plan", "schema": "pr158-session-b-paired-v1", "suite": args.suite,
                          "measurement_kind": "allocation_diagnostic" if allocation else "performance",
                          "rounds": rounds, "duration_ms": duration, "seed": args.seed, "cpu": args.cpu,
                          "same_elf_aa": same_elf_aa,
                          "lock": str(args.lock.resolve()), "execution_wall_time_start": time.time(),
                          "clock_tool_observation": args.actual_time,
                          "boot_id": Path("/proc/sys/kernel/random/boot_id").read_text().strip(),
                          "clock_ticks_per_second": os.sysconf("SC_CLK_TCK"), "builds": builds,
                          "cases": cases, "plan": plan,
                          "notes": "P99 is a whole-batch closed-loop histogram upper bound; CPU/RSS include the driver. Steal ticks cover the complete child execution. Same-ELF A/A is labeled separately, without subtraction or acceptance decisions."}
                emit(header)
                print(json.dumps({"status": "running", "suite": args.suite, "cells": rounds * len(cases) * 2}), flush=True)
                rows = []
                for block, schedule in enumerate(plan):
                    for case_index, order in schedule:
                        case = cases[case_index]
                        for position, arm in enumerate(order):
                            build, driver = builds[arm], builds[arm]["drivers"][driver_name]
                            label = arm + ":" + build["source_head"]
                            command = [driver["path"], "--label", label, "--workload", case["workload"],
                                       "--n", str(case["n"]), "--cardinality", str(case["cardinality"]),
                                       "--large-bytes", str(case["large_bytes"]), "--duration-ms", str(duration),
                                       "--batch", str(case["batch"]), "--shards", str(case.get("shards", 256)), "--warmup", "8"]
                            context = {"phase": "probe", "block": block, "case": case["id"], "arm": arm,
                                       "pair_order": order, "position": position, "command": command,
                                       "cpu": args.cpu, "elf_sha256": driver["sha256"],
                                       "manifest_sha256": build["manifest_sha256"],
                                       "source_head": build["source_head"], "source_head_tree": build["source_head_tree"],
                                       "source_diff_sha256": build["source_diff_sha256"],
                                       "source_files_sha256": build["source_files_sha256"],
                                       "measurement_kind": header["measurement_kind"], "same_elf_aa": same_elf_aa,
                                       "stdout": "", "stderr": "", "execution_wall_time_start": time.time()}
                            context["proc_stat_before"] = cpu_stat(args.cpu)
                            started = time.monotonic()
                            completed = subprocess.run(command, capture_output=True, text=True, timeout=args.timeout,
                                                       preexec_fn=lambda: os.sched_setaffinity(0, {args.cpu}))
                            context.update(stdout=completed.stdout, stderr=completed.stderr, exit_code=completed.returncode,
                                           execution_seconds=time.monotonic() - started)
                            context["proc_stat_after"] = cpu_stat(args.cpu)
                            require(completed.returncode == 0, f"probe exited {completed.returncode}")
                            raw = json.loads(completed.stdout, parse_float=finite_json_number,
                                             parse_constant=finite_json_number)
                            context["raw"] = raw
                            require(raw.get("status") == "ok" and raw.get("final_state_verified") is True,
                                    "probe correctness gate failed")
                            for key, value in {"label": label, "workload": case["workload"], "n": case["n"],
                                               "requested_cardinality": case["cardinality"], "large_bytes": case["large_bytes"],
                                               "target_duration_ms": duration, "batch_cycles": case["batch"],
                                               "shards": case.get("shards", 256), "warmup_cycles": 8, "allocation_probe": allocation}.items():
                                require(raw.get(key) == value, f"probe contract differs: {key}")
                            require(raw.get("latency_samples", 0) > 0 and raw.get("elapsed_ns", 0) >= duration * 1_000_000,
                                    "probe time/sample gate failed")
                            require(isinstance(raw.get("allocations"), dict) if allocation else raw.get("allocations") is None,
                                    "allocation and performance artifacts must remain separate")
                            context.update(kind="measurement", status="ok", final_state_verified=True,
                                           p99_resolution_limited=raw["latency_samples"] < 100, steal_delta_ticks={
                                cpu: after["steal_ticks"] - context["proc_stat_before"][cpu]["steal_ticks"]
                                for cpu, after in context["proc_stat_after"].items()})
                            emit(context)
                            rows.append(context)
                            print(json.dumps({"status": "cell", "done": len(rows), "block": block,
                                              "case": case["id"], "arm": arm}), flush=True)
                context = {"phase": "summary", "stdout": "", "stderr": ""}
                summary_path.parent.mkdir(parents=True, exist_ok=True)
                with summary_path.open("x", encoding="utf8") as stream:
                    json.dump({"schema": header["schema"], "suite": args.suite, "source_jsonl": str(args.out.resolve()),
                               "measurement_kind": header["measurement_kind"], "completed_cells": len(rows),
                               "same_elf_aa": same_elf_aa,
                               "cases": summarize(rows, cases, allocation), "notes": header["notes"]},
                              stream, indent=2, allow_nan=False)
                    stream.write("\n")
                emit({"kind": "complete", "status": "ok", "cells": len(rows), "summary": str(summary_path.resolve())})
                print(json.dumps({"status": "complete", "cells": len(rows), "summary": str(summary_path)}), flush=True)
                return 0
            except (Exception, KeyboardInterrupt) as error:
                if isinstance(error, subprocess.TimeoutExpired):
                    for key in ("stdout", "stderr"):
                        value = getattr(error, key) or ""
                        context[key] = value.decode("utf8", "replace") if isinstance(value, bytes) else value
                if context.get("phase") == "probe" and "proc_stat_after" not in context:
                    try:
                        context["proc_stat_after"] = cpu_stat(args.cpu)
                    except Exception as stat_error:
                        context["proc_stat_after_error"] = repr(stat_error)
                context.update(kind="failure", status="error", error=repr(error), traceback=traceback.format_exc())
                emit(context)
                print(json.dumps({"status": "failed", "phase": context["phase"], "error": repr(error)}), flush=True)
                return 1


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except OSError as error:
        print(json.dumps({"kind": "failure", "status": "error", "phase": "output_or_lock",
                          "error": repr(error), "stdout": "", "stderr": ""}), file=sys.stderr, flush=True)
        raise SystemExit(1)
