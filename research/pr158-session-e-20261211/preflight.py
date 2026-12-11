#!/usr/bin/env python3
"""Bounded correctness preflight of already-linked drivers; never a benchmark.

Run under nice -n 19. The one-millisecond interval only checks each driver's
reporting/barrier protocol. Its timing fields are retained as raw evidence and
must not be used to compare performance. Stop at the first failure, preserving
all commands and output. This script does not compile or modify production.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import selectors
import subprocess
import sys
import time
import traceback
from zoneinfo import ZoneInfo

sys.dont_write_bytecode = True
import plans

PARENT = "3207c15d75d926846fde6d3e368d4de81a4dca3d"
ROOT = Path("/workspace/scratch/8723926469fb")
HERE = Path(__file__).resolve().parent
DURATION_MS = 1
TIMEOUT_SECONDS = 3


def sha256(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for chunk in iter(lambda: stream.read(4 * 1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def now():
    instant = datetime.now(timezone.utc)
    return {
        "utc": instant.isoformat(),
        "asia_shanghai": instant.astimezone(ZoneInfo("Asia/Shanghai")).isoformat(),
    }


def save(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def receipt(path, expected=None):
    path = Path(path).resolve()
    observed = sha256(path)
    if expected is not None:
        require(observed == expected, f"SHA-256 mismatch: {path}")
    return {"path": str(path), "sha256": observed, "bytes": path.stat().st_size}


def identities(args):
    driver_manifest_path = args.drivers / "manifest.json"
    server_manifest_path = args.server.parent / "manifest.json"
    driver_manifest = json.loads(driver_manifest_path.read_text())
    server_manifest = json.loads(server_manifest_path.read_text())
    require(driver_manifest["metadata_only"] is False, "Drivers must be linked executables")
    require(server_manifest["head"] == PARENT, "Unexpected frozen baseline SHA")
    require(server_manifest["complete"] and server_manifest["exit_code"] == 0
            and server_manifest["sources_unchanged"], "Incomplete or changed baseline build")
    require(server_manifest["source_diff_sha256"] == hashlib.sha256(b"").hexdigest(),
            "Frozen baseline has a source diff")
    features = server_manifest["core_rlib"]["features"]
    require(set(("json", "search", "vector")).issubset(features), "Missing baseline capabilities")
    libraries = {
        name: receipt(item["path"], item["sha256"])
        for name, item in driver_manifest["libraries"].items()
    }
    for name, entry in (("nazo_state", "core_rlib"), ("nazo_state_server", "service_rlib")):
        require(libraries[name]["sha256"] == server_manifest[entry]["sha256"],
                f"Driver and server library identities differ: {name}")
    drivers = {}
    for name in ("native", "json", "service"):
        declared = driver_manifest["drivers"][name]
        binary = args.drivers / f"{name}-driver"
        drivers[name] = {
            "binary": receipt(binary, declared["artifact_sha256"]),
            "source": receipt(HERE / f"{name}_driver.rs", declared["source_sha256"]),
        }
        require(os.access(binary, os.X_OK), f"Driver is not executable: {binary}")
    return {
        "parent": PARENT, "parent_tree": server_manifest["head_tree"],
        "driver_manifest": receipt(driver_manifest_path),
        "server_manifest": receipt(server_manifest_path),
        "cargo_artifacts": receipt(driver_manifest["artifacts_path"], driver_manifest["artifacts_sha256"]),
        "drivers": drivers, "libraries": libraries,
        "server": receipt(args.server, server_manifest["server"]["sha256"]),
        "rustc": driver_manifest["rustc"], "features": driver_manifest["features"],
        "profile": driver_manifest["profile"],
        "preflight_source": receipt(Path(__file__)), "plan_source": receipt(HERE / "plans.py"),
    }


def cases():
    result = []
    for source in ("hash", "json"):
        for k in (0, 1, 31):
            result.append({"name": f"native-knn-{source}-k{k}", "driver": "native",
                           "args": ["knn", "17", "16", str(k), source, "1"],
                           "n": 17, "dim": 16, "k": k, "source": source, "workload": "knn"})
    for source in ("dense", "sparse"):
        result.append({"name": f"native-vector-{source}", "driver": "native",
                       "args": ["vector", "17", "16", "5", source, "1"],
                       "n": 17, "dim": 16, "k": 5, "source": source, "workload": "vector"})
    for mode in ("select", "read", "write"):
        result.append({"name": f"native-json-{mode}", "driver": "json",
                       "args": [mode, "8", "1"], "mode": mode, "rows": 8})
    small_plans = [plans.knn(17, 16, 5, "hash"), plans.json_read(8),
                   plans.knn(7, 4, 3, "json"), plans.vector(17, 16, 5), plans.kv()]
    for surface in ("embedded", "tcp"):
        for plan in small_plans:
            result.append({"name": f"{surface}-{plan['label']}", "driver": "service",
                           "surface": surface, "plan": plan})
    for surface in ("write", "sync"):
        plan = plans.json_write(8)
        result.append({"name": f"{surface}-{plan['label']}", "driver": "service",
                       "surface": surface, "plan": plan})
    return result


def validate(case, stdout):
    events = [json.loads(line) for line in stdout.decode().splitlines() if line.strip()]
    expected_events = ["ready", "measured"] + ([] if case["driver"] == "native" else ["done"])
    require([event.get("event") for event in events] == expected_events, "Unexpected driver event sequence")
    ready, measured = events[:2]
    if case["driver"] == "native":
        identity = {key: case[key] for key in ("workload", "n", "dim", "k", "source")}
        identity.update(duration_ms=DURATION_MS, storage="Memory", shards=4)
        for event in (ready, measured):
            require(all(event["configuration"][key] == value for key, value in identity.items()),
                    "Native configuration does not match command")
        require(ready["configuration"] == measured["configuration"], "Native identity changed")
        cycle = 8
        require(ready["warmup_queries"] == cycle, "Unexpected native warmup count")
        require(ready["response_counts"] == [min(case["n"], case["k"])] * cycle,
                "Native result counts differ from min(k,n)")
        require(len(ready["response_digests"]) == cycle
                and ready["response_digests"] == measured["response_digests"], "Native response digest mismatch")
        operations = measured["operations"]
        require(measured["all_replies_verified"] is True, "Native replies were not verified")
        require(measured["verified_hits"] == operations * min(case["n"], case["k"]),
                "Native verified-hit count mismatch")
        require(measured["timer_check_interval_queries"] == cycle, "Native cycle count mismatch")
        histogram = measured["histogram"]
        require(histogram["count"] == operations, "Native histogram count mismatch")
        buckets = histogram["nonzero_buckets"]
        if case["workload"] == "knn":
            require(ready["query_count"] == cycle, "KNN query count mismatch")
            require(ready["points_per_document"] == (3 if case["source"] == "json" else 1),
                    "KNN document point count mismatch")
        else:
            checks = ready["preflight"]
            require(checks["checks"] == measured["preflight_checks"] == len(checks["cases"]) == 11,
                    "Vector preflight count mismatch")
            require(checks["success_queries"] == 8 and checks["expected_errors"] == 3
                    and checks["excluded_from_timing"] is True, "Vector preflight reporting mismatch")
            require(checks["filter_matching_rows"] == sum(i % 3 != 0 and i > 1 for i in range(case["n"])),
                    "Vector filter fixture count mismatch")
            expected_checks = {"filter-default-epsilon", "filter-top-one", "count-zero",
                               "query-dimension", "dimension-before-count-zero"}
            expected_checks.update(f"epsilon-{relation}-filter-{filtered}" for relation in
                                   ("below", "equal", "above") for filtered in ("false", "true"))
            require({row["case"] for row in checks["cases"]} == expected_checks, "Vector preflight cases missing")
    else:
        require(measured["verified"] is True and events[2]["verified"] is True,
                "Driver did not verify measured and postflight replies")
        operations = measured["ops"]
        buckets = measured["histogram"]
        if case["driver"] == "json":
            for event in (ready, measured):
                require(event["mode"] == case["mode"] and event["rows"] == case["rows"],
                        "JSON identity mismatch")
            require(len(ready["paths"]) == len(ready["selected_counts"]) == 8,
                    "JSON selection count mismatch")
            cycle = ready["cycle_operations"]
            require(cycle == len(ready["paths"]) * ready["value_phases"]
                    and measured["cycle_operations"] == cycle, "JSON operation cycle mismatch")
        else:
            cycle = len(case["plan"]["queries"])
            require(ready["queries"] == cycle, "Service query count mismatch")
            require(ready["label"] == measured["label"] == case["plan"]["label"], "Service plan label mismatch")
        require(ready["preflight_verified_ops"] == cycle * 8, "Warmup verification count mismatch")
    require(operations > 0 and operations % cycle == 0, "Incomplete or empty verified cycle")
    require(sum(count for _, count in buckets) == operations, "Histogram and verified operation counts differ")
    require(all(count > 0 for _, count in buckets), "Invalid histogram count")
    return {"events": expected_events, "exit_zero_required": True,
            "verified_operations": operations, "cycle_operations": cycle,
            "histogram_count_matches": True, "timing_used_for_performance": False}


def run_case(case, directory, identity):
    directory.mkdir()
    data = directory / "data"
    data.mkdir()
    result = {"name": case["name"], "started": now(), "driver": case["driver"],
              "binary": identity["drivers"][case["driver"]]["binary"],
              "data_directory": str(data), "nice": os.getpriority(os.PRIO_PROCESS, 0),
              "stdin_hex": "0a0a", "passed": False}
    process = None
    errors = None
    output = b""
    stderr = b""
    try:
        arguments = case.get("args")
        if case["driver"] == "service":
            plan_path = directory / "plan.json"
            save(plan_path, case["plan"])
            result["plan"] = receipt(plan_path)
            endpoint = str(data)
            if case["surface"] == "tcp":
                server_command = [identity["server"]["path"], "127.0.0.1:0", "1"]
                save(directory / "server-command.json", {"argv": server_command, "cwd": str(data),
                     "server": identity["server"], "nice": result["nice"], "connection_limit": 1})
                errors = (directory / "server-stderr.log").open("wb")
                process = subprocess.Popen(server_command, cwd=data, stdout=subprocess.PIPE, stderr=errors)
                result["server_pid"] = process.pid
                result["server_nice"] = os.getpriority(os.PRIO_PROCESS, process.pid)
                with selectors.DefaultSelector() as ready:
                    ready.register(process.stdout, selectors.EVENT_READ)
                    require(bool(ready.select(timeout=2)), "Server did not report its endpoint within two seconds")
                    startup = process.stdout.readline()
                (directory / "server-stdout.log").write_bytes(startup)
                endpoint = startup.decode().strip()
                require(endpoint.startswith("127.0.0.1:") and int(endpoint.rsplit(":", 1)[1]) > 0,
                        f"Unexpected server endpoint: {endpoint}")
                result["listening_address"] = endpoint
            arguments = [case["surface"], endpoint, str(plan_path), str(DURATION_MS)]
        command = [result["binary"]["path"], *arguments]
        save(directory / "command.json", {"argv": command, "cwd": str(data), "nice": result["nice"],
             "stdin_hex": result["stdin_hex"], "timeout_seconds": TIMEOUT_SECONDS})
        try:
            completed = subprocess.run(command, input=b"\n\n", stdout=subprocess.PIPE,
                                       stderr=subprocess.PIPE, cwd=data, timeout=TIMEOUT_SECONDS)
            output, stderr = completed.stdout, completed.stderr
            result["exit_code"] = completed.returncode
        except subprocess.TimeoutExpired as error:
            output, stderr = error.stdout or b"", error.stderr or b""
            result["exit_code"] = None
            result["timed_out"] = True
            raise
        require(result["exit_code"] == 0, f"Driver exited with {result['exit_code']}")
        result["validation"] = validate(case, output)
        result["passed"] = True
    except Exception as error:
        result["error"] = {"type": type(error).__name__, "message": str(error), "traceback": traceback.format_exc()}
    finally:
        if process is not None:
            if process.poll() is None:
                process.terminate()
                result["server_cleanup"] = "SIGTERM to the Popen-owned PID only"
            try:
                process.wait(timeout=1)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=1)
                result["server_cleanup"] = "SIGKILL to the Popen-owned PID after one-second timeout"
            result["server_exit_code"] = process.returncode
            if process.stdout is not None:
                with (directory / "server-stdout.log").open("ab") as stream:
                    stream.write(process.stdout.read())
                process.stdout.close()
        if errors is not None:
            errors.close()
        (directory / "stdout.jsonl").write_bytes(output)
        (directory / "stderr.log").write_bytes(stderr)
        result["files"] = {name: receipt(directory / name) for name in (
            "command.json", "stdout.jsonl", "stderr.log", "server-command.json",
            "server-stdout.log", "server-stderr.log") if (directory / name).exists()}
        result["finished"] = now()
        save(directory / "result.json", result)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--drivers", type=Path, default=ROOT / "validation/parent-drivers-v1")
    parser.add_argument("--server", type=Path,
                        default=Path("/workspace/scratch/651d6a022ed6/build/parent-full-v1/server"))
    parser.add_argument("--output", type=Path, default=ROOT / "validation/parent-preflight-v1")
    args = parser.parse_args()
    args.drivers, args.server, args.output = args.drivers.resolve(), args.server.resolve(), args.output.resolve()
    require(os.getpriority(os.PRIO_PROCESS, 0) == 19, "Run this script under nice -n 19")
    args.output.mkdir(parents=True, exist_ok=False)
    report = {"session": "E", "purpose": "Finite correctness and driver-protocol preflight",
              "started": now(), "limits": {"n_max": 17, "dimensions_max": 16, "json_rows_max": 8,
              "duration_ms": DURATION_MS, "nice": 19, "concurrent_drivers_max": 1,
              "concurrent_servers_max": 1, "concurrent_tcp_connections_max": 1},
              "performance_conclusion": None, "timing_use": "Protocol validation only",
              "cases": [], "passed": False, "stopped_on_first_failure": False}
    try:
        identity = identities(args)
        save(args.output / "manifest.json", identity)
        matrix = cases()
        report["planned_cases"] = [case["name"] for case in matrix]
        # This wall bound limits the finite correctness run, not any operation's
        # performance. A timeout is a failed preflight and is retained unchanged.
        deadline = time.monotonic() + 15
        for index, case in enumerate(matrix):
            require(time.monotonic() < deadline, "Finite preflight wall budget exhausted")
            directory = args.output / f"{index:02d}-{case['name']}"
            result = run_case(case, directory, identity)
            report["cases"].append({"name": case["name"], "passed": result["passed"],
                                    "result": receipt(directory / "result.json")})
            save(args.output / "result.json", report)
            print(json.dumps({"case": case["name"], "passed": result["passed"],
                              "error": result.get("error", {}).get("message")}), flush=True)
            if not result["passed"]:
                report["stopped_on_first_failure"] = True
                break
        report["passed"] = len(report["cases"]) == len(matrix) and all(case["passed"] for case in report["cases"])
    except Exception as error:
        report["error"] = {"type": type(error).__name__, "message": str(error), "traceback": traceback.format_exc()}
        report["stopped_on_first_failure"] = True
    finally:
        report["finished"] = now()
        save(args.output / "result.json", report)
    print(json.dumps({"evidence": str(args.output), "passed": report["passed"],
                      "cases_executed": len(report["cases"]), "error": report.get("error")}), flush=True)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
