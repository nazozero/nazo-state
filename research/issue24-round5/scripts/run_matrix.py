#!/usr/bin/env python3
"""Serialized source-bound exploratory matrix. Keeps every aggregate row."""
import ctypes
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import struct
import subprocess
import time

from run_checks import ROOT, WORK, ENV, source_hashes

BINARY = WORK / "prototype/target/release/nazo-state-issue24-actions"
SEEDS = [11, 23, 37, 51, 79]
GRID_VARIANTS = ["grid-direct", "grid-eager", "grid-scan", "grid-factored"]
COIMAGE_VARIANTS = ["coimage-direct", "coimage-eager", "coimage-lazy"]
GRID = [(32, 16, 1, 20), (32, 256, 1, 20), (32, 1024, 1, 20),
        (32, 1024, 1, 100), (32, 1024, 2, 20), (32, 256, 1, 95), (1, 1, 1, 20)]
COIMAGE = [(1, 256, 1, 20), (1, 4096, 1, 20), (1, 65536, 1, 20), (1, 4096, 1, 100)]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def pmu_probe():
    if platform.machine() != "x86_64":
        return {"attempted": False, "reason": "syscall number specified only for x86_64"}
    attr = ctypes.create_string_buffer(128)
    struct.pack_into("IIQ", attr, 0, 0, 128, 0)  # HARDWARE, attr size, cycles.
    struct.pack_into("Q", attr, 40, 1 | (1 << 5) | (1 << 6))
    libc = ctypes.CDLL(None, use_errno=True)
    fd = libc.syscall(298, ctypes.byref(attr), 0, -1, -1, 0)
    errno = ctypes.get_errno() if fd < 0 else 0
    if fd >= 0:
        os.close(fd)
    return {"attempted": True, "event": "PERF_COUNT_HW_CPU_CYCLES",
            "syscall": 298, "attr_bytes": 128, "return": fd,
            "errno": errno, "error": os.strerror(errno) if errno else None,
            "counter_measurement": None}


def plan():
    throughput = [(variant, *shape) for shape in GRID for variant in GRID_VARIANTS]
    throughput += [(variant, *shape) for shape in COIMAGE for variant in COIMAGE_VARIANTS]
    latency = [(v, 32, 1024, 1, 20) for v in GRID_VARIANTS]
    latency += [(v, 32, 1024, 1, 100) for v in ["grid-direct", "grid-eager", "grid-factored"]]
    latency += [(v, 32, 1024, 2, 20) for v in ["grid-eager", "grid-factored"]]
    latency += [(v, 1, 4096, 1, 20) for v in COIMAGE_VARIANTS]
    executions = []
    for mode, configurations, seeds in [("throughput", throughput, SEEDS),
                                        ("latency", latency, SEEDS[:3])]:
        for repetition, seed in enumerate(seeds):
            shuffled = configurations.copy()
            random.Random(0x24_2026 + seed + (mode == "latency")).shuffle(shuffled)
            for variant, rows, cols, replicas, point in shuffled:
                operations = 65536 if mode == "latency" else (4096 if rows * cols * replicas >= 65536 else 16384)
                executions.append({"mode": mode, "variant": variant, "rows": rows,
                                   "columns": cols, "replicas": replicas, "operations": operations,
                                   "point_percent": point, "seed": seed, "repetition": repetition})
    return executions


def main():
    output = WORK / "evidence/matrix.jsonl"
    provenance = WORK / "evidence/matrix.provenance.json"
    if output.exists() or provenance.exists():
        raise RuntimeError("refusing to overwrite a prior matrix")
    checks = json.loads((WORK / "evidence/checks.json").read_text())
    assert checks["passed"]
    for name, expected in checks["source_sha256"].items():
        assert sha(ROOT / name) == expected, name
    assert sha(BINARY) == checks["binary_sha256"][str(BINARY.relative_to(ROOT))]
    before = source_hashes()
    binary_before = sha(BINARY)
    affinity = sorted(os.sched_getaffinity(0))
    os.sched_setaffinity(0, {affinity[0]})
    chosen = sorted(os.sched_getaffinity(0))
    assert chosen == [affinity[0]]
    cpu = next((line.split(":", 1)[1].strip()
                for line in Path("/proc/cpuinfo").read_text().splitlines()
                if line.startswith("model name")), None)
    executions = plan()
    meta = {"source_commit": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
            "executed_rust_source_commit": checks["source_commit"],
            "compiler": subprocess.check_output(["rustc", "+1.100.0", "--version", "--verbose"], env=ENV, text=True),
            "source_sha256": before, "binary_sha256_before": binary_before,
            "machine": platform.machine(), "kernel": platform.release(), "advertised_cpu": cpu,
            "logical_affinity_before": affinity, "logical_affinity_during": chosen,
            "physical_exclusivity": False,
            "sysfs_cpu_topology_available": Path("/sys/devices/system/cpu/cpu0/topology").exists(),
            "pmu_probe": pmu_probe(), "expected_rows": len(executions), "plan": executions,
            "execution_timeout_seconds_per_row": 60, "evidence_class": "exploratory_shared_host",
            "started_unix_ns": time.time_ns(), "completed_rows": 0}
    provenance.write_text(json.dumps(meta, indent=2) + "\n")
    status = "incomplete"
    try:
        with output.open("x") as stream:
            for index, item in enumerate(executions):
                command = [str(BINARY), item["mode"], item["variant"], str(item["rows"]),
                           str(item["columns"]), str(item["replicas"]), str(item["operations"]),
                           str(item["point_percent"]), str(item["seed"])]
                started = time.time_ns()
                run = subprocess.run(command, cwd=ROOT, env=ENV, capture_output=True, text=True, timeout=60)
                if run.returncode:
                    meta["failure"] = {"index": index, "command": command,
                                       "exit_code": run.returncode, "stdout": run.stdout, "stderr": run.stderr}
                    raise RuntimeError("measurement command failed")
                row = json.loads(run.stdout)
                row["repetition"] = item["repetition"]
                row["process_wall_ns"] = time.time_ns() - started
                row["sequence"] = index
                for key in ["mode", "variant", "rows", "columns", "replicas", "operations", "point_percent", "seed"]:
                    assert row[key] == item[key], (key, item, row)
                assert row["sample_count"] == (item["operations"] if item["mode"] == "latency" else 0)
                assert row["physical_exclusivity"] is False
                stream.write(json.dumps(row, separators=(",", ":")) + "\n")
                stream.flush()
                meta["completed_rows"] = index + 1
                if (index + 1) % 20 == 0:
                    print(json.dumps({"completed_rows": index + 1, "total": len(executions)}), flush=True)
        status = "complete"
    except Exception as error:
        meta.setdefault("failure", {}).update({
            "exception": type(error).__name__, "message": str(error),
            "completed_rows": meta["completed_rows"]})
        raise
    finally:
        meta["status"] = status
        meta["finished_unix_ns"] = time.time_ns()
        meta["source_unchanged"] = before == source_hashes()
        meta["binary_sha256_after"] = sha(BINARY)
        meta["binary_unchanged"] = binary_before == meta["binary_sha256_after"]
        meta["logical_affinity_after"] = sorted(os.sched_getaffinity(0))
        meta["rows_sha256"] = sha(output) if output.exists() else None
        provenance.write_text(json.dumps(meta, indent=2) + "\n")
        os.sched_setaffinity(0, affinity)
    assert meta["source_unchanged"] and meta["binary_unchanged"]
    assert meta["logical_affinity_after"] == chosen
    print(json.dumps({"completed": len(executions), "pmu_probe": meta["pmu_probe"]}), flush=True)


if __name__ == "__main__":
    main()

