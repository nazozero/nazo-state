#!/usr/bin/env python3
"""Collect observed guest capabilities. This cannot certify physical admission."""
import argparse
import ctypes
import datetime
import errno
import hashlib
import json
import os
from pathlib import Path
import platform
import resource
import shutil
import subprocess


def file_observation(path):
    try:
        return {"value": Path(path).read_text().strip(), "error": None}
    except OSError as exc:
        return {"value": None, "error": {"errno": exc.errno, "message": str(exc)}}


def command_observation(argv):
    try:
        proc = subprocess.run(argv, capture_output=True, text=True, timeout=15)
        return {"argv": argv, "exit_code": proc.returncode,
                "stdout": proc.stdout.strip(), "stderr": proc.stderr.strip()}
    except (OSError, subprocess.TimeoutExpired) as exc:
        return {"argv": argv, "exit_code": None, "error": str(exc)}


class PerfAttr(ctypes.Structure):
    # PERF_ATTR_SIZE_VER0. Unused tail fields are deliberately absent.
    _fields_ = [("kind", ctypes.c_uint32), ("size", ctypes.c_uint32),
                ("config", ctypes.c_uint64), ("sample_period", ctypes.c_uint64),
                ("sample_type", ctypes.c_uint64), ("read_format", ctypes.c_uint64),
                ("flags", ctypes.c_uint64), ("wakeup_events", ctypes.c_uint32),
                ("bp_type", ctypes.c_uint32), ("config1", ctypes.c_uint64)]


def perf_probe(name, kind, config):
    record = {"event": name, "type": kind, "config": config,
              "raw_count": None, "time_enabled_ns": None, "time_running_ns": None,
              "user_only": True, "error": None}
    number = {"x86_64": 298, "aarch64": 241}.get(platform.machine())
    if platform.system() != "Linux" or number is None:
        record["error"] = {"stage": "architecture", "message": "unsupported syscall ABI"}
        return record
    library = ctypes.CDLL(None, use_errno=True)
    library.syscall.restype = ctypes.c_long
    attr = PerfAttr(kind=kind, size=ctypes.sizeof(PerfAttr), config=config,
                    read_format=3, flags=1 | (1 << 5) | (1 << 6))
    # Only the calling thread, disabled initially, kernel/hypervisor excluded.
    fd = library.syscall(ctypes.c_long(number), ctypes.byref(attr), ctypes.c_int(0),
                         ctypes.c_int(-1), ctypes.c_int(-1), ctypes.c_ulong(8))
    if fd < 0:
        code = ctypes.get_errno()
        record["error"] = {"stage": "perf_event_open", "errno": code,
                           "name": errno.errorcode.get(code), "message": os.strerror(code)}
        return record
    try:
        # This is an access probe, not a performance measurement or calibration.
        for stage, request in [("reset", 0x2403), ("enable", 0x2400), ("disable", 0x2401)]:
            if library.ioctl(ctypes.c_int(fd), ctypes.c_ulong(request), ctypes.c_ulong(0)):
                code = ctypes.get_errno()
                record["error"] = {"stage": stage, "errno": code,
                                   "name": errno.errorcode.get(code), "message": os.strerror(code)}
                return record
        data = os.read(fd, 24)
        if len(data) != 24:
            record["error"] = {"stage": "read", "message": "expected 24 bytes", "bytes": len(data)}
            return record
        import struct
        count, enabled, running = struct.unpack("=QQQ", data)
        record.update(raw_count=count, time_enabled_ns=enabled, time_running_ns=running)
        if not running:
            record["error"] = {"stage": "scheduling", "message": "event did not run"}
    except OSError as exc:
        record["error"] = {"stage": "read", "errno": exc.errno, "message": str(exc)}
    finally:
        os.close(fd)
    return record


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--rustc", default="/home/agent/.cargo/bin/rustc")
    args = parser.parse_args()
    affinity = sorted(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else None
    affinity_check = {"requested": None, "observed": None, "restored": None, "error": None}
    if affinity:
        try:
            affinity_check["requested"] = [affinity[0]]
            os.sched_setaffinity(0, {affinity[0]})
            affinity_check["observed"] = sorted(os.sched_getaffinity(0))
        except OSError as exc:
            affinity_check["error"] = str(exc)
        finally:
            os.sched_setaffinity(0, affinity)
            affinity_check["restored"] = sorted(os.sched_getaffinity(0))
    first_cpu = (file_observation("/proc/cpuinfo")["value"] or "").split("\n\n")[0]
    cpu = {key.strip(): value.strip() for key, value in
           (line.split(":", 1) for line in first_cpu.splitlines() if ":" in line)}
    fields = ["vendor_id", "cpu family", "model", "model name", "stepping", "microcode",
              "cpu MHz", "cache size", "clflush size", "cache_alignment"]
    paths = ["/proc/self/cgroup", "/proc/sys/kernel/perf_event_paranoid",
             "/sys/fs/cgroup/cpu.max", "/sys/fs/cgroup/cpu.stat",
             "/sys/fs/cgroup/cpuset.cpus.effective", "/sys/fs/cgroup/cpuset.cpus.partition",
             "/sys/fs/cgroup/memory.max", "/sys/devices/system/cpu/possible",
             "/sys/devices/system/cpu/isolated", "/sys/devices/system/cpu/nohz_full",
             "/sys/devices/system/cpu/cpu0/topology/thread_siblings_list",
             "/sys/devices/system/cpu/cpu0/topology/core_id",
             "/sys/devices/system/cpu/cpu0/cache/index0/shared_cpu_list",
             "/sys/devices/system/cpu/cpu0/cache/index0/coherency_line_size",
             "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor",
             "/sys/kernel/mm/transparent_hugepage/enabled"]
    events = [("cycles", 0, 0), ("instructions", 0, 1), ("cache_references", 0, 2),
              ("cache_misses", 0, 3), ("branches", 0, 4), ("branch_misses", 0, 5),
              ("software_cpu_clock", 1, 0), ("software_task_clock", 1, 1)]
    usage = resource.getrusage(resource.RUSAGE_SELF)
    rust = command_observation([args.rustc, "+1.100.0", "-Vv"])
    out = {"schema_version": 1,
           "captured_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
           "user_timezone": "Asia/Shanghai", "kernel": platform.release(),
           "machine": platform.machine(), "cpu_advertised": {k: cpu.get(k) for k in fields},
           "hypervisor_flag": "hypervisor" in cpu.get("flags", "").split(),
           "logical_affinity": affinity, "affinity_probe": affinity_check,
           "files": {p: file_observation(p) for p in paths},
           "lscpu": command_observation(["lscpu"]),
           "tools": {name: shutil.which(name) for name in ["perf", "taskset", "gh", "valkey-server"]},
           "rustc": rust, "exact_toolchain": rust.get("exit_code") == 0 and "release: 1.100.0\n" in rust.get("stdout", "") + "\n",
           "pmu_access_probes": [perf_probe(*event) for event in events],
           "unavailable_named_events": {k: None for k in ["tlb_misses", "rfo", "hitm", "coherence_bytes"]},
           "resource_observation": {"scope": "this admission process only, not a benchmark",
              "user_cpu_seconds": usage.ru_utime, "system_cpu_seconds": usage.ru_stime,
              "minor_faults": usage.ru_minflt, "major_faults": usage.ru_majflt,
              "voluntary_context_switches": usage.ru_nvcsw,
              "involuntary_context_switches": usage.ru_nivcsw,
              "smaps_rollup": file_observation("/proc/self/smaps_rollup")},
           "physical_reservation_receipt": None, "physical_topology_verified": False,
           "physical_numa_placement_verified": False, "formal_admission": "blocked",
           "classification": "guest capability observation; future timings exploratory only",
           "admission_script_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
           "blockers": ["No independently reviewed physical reservation receipt supplied",
                        "Guest affinity does not identify physical backing, siblings or competing tenants",
                        "Physical topology, IRQ, frequency and memory placement policy not verified"]}
    if any(p["error"] for p in out["pmu_access_probes"][:6]):
        out["blockers"].append("One or more generic hardware PMU access probes failed")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(out, indent=2) + "\n")
    print(json.dumps({"output": str(args.output), "formal_admission": out["formal_admission"],
                      "exact_toolchain": out["exact_toolchain"],
                      "pmu_errors": {p["event"]: p["error"] for p in out["pmu_access_probes"]}}))


if __name__ == "__main__":
    main()
