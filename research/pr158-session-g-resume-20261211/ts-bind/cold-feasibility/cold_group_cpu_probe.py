#!/usr/bin/env python3
"""One light OS-accounting probe; no Nazo-State code, server or benchmark."""
import ctypes
import datetime
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import threading
import time


def child():
    print(json.dumps({"phase": "ready", "pid": os.getpid(), "process_cpu_ns": time.process_time_ns()}), flush=True)
    if sys.stdin.readline().strip() != "run":
        raise RuntimeError("missing run barrier")
    thread_record = {}

    def worker():
        before = time.thread_time_ns()
        value = 0
        for i in range(50000):
            value = (value + i) & 0xffffffff
        after = time.thread_time_ns()
        thread_record.update(native_tid=threading.get_native_id(), before_ns=before,
                             after_ns=after, cpu_ns=after-before, checksum=value)

    thread = threading.Thread(target=worker)
    thread.start()
    thread.join()
    if thread.is_alive():
        raise RuntimeError("worker did not exit")
    print(json.dumps({"phase": "measured_after_worker_join", "pid": os.getpid(),
                      "process_cpu_ns": time.process_time_ns(), "worker": thread_record,
                      "worker_joined": True}), flush=True)
    if sys.stdin.readline().strip() != "finish":
        raise RuntimeError("missing finish barrier")


def parent(output):
    source = Path(__file__).read_bytes()
    libc = ctypes.CDLL(None, use_errno=True)
    getclock = libc.clock_getcpuclockid
    getclock.argtypes = [ctypes.c_int, ctypes.POINTER(ctypes.c_int)]
    getclock.restype = ctypes.c_int
    started = datetime.datetime.now(datetime.timezone.utc).isoformat()
    task = subprocess.Popen([sys.executable, __file__, "child"], stdin=subprocess.PIPE,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        ready = json.loads(task.stdout.readline())
        if ready["phase"] != "ready" or ready["pid"] != task.pid:
            raise RuntimeError("child ready identity mismatch")
        clockid = ctypes.c_int()
        status = getclock(task.pid, ctypes.byref(clockid))
        if status:
            raise RuntimeError(f"clock_getcpuclockid failed: {status}")
        before = time.clock_gettime_ns(clockid.value)
        resolution_seconds = time.clock_getres(clockid.value)
        task.stdin.write("run\n")
        task.stdin.flush()
        measured = json.loads(task.stdout.readline())
        after = time.clock_gettime_ns(clockid.value)
        if measured["phase"] != "measured_after_worker_join" or measured["pid"] != task.pid:
            raise RuntimeError("child measured identity mismatch")
        worker = measured["worker"]
        checks = {
            "child_alive_for_both_group_clock_reads": task.poll() is None,
            "worker_joined_before_final_group_read": measured["worker_joined"] is True,
            "group_clock_monotonic": after >= before,
            "worker_cpu_positive": worker["cpu_ns"] > 0,
            "group_interval_covers_joined_worker_cpu": after-before >= worker["cpu_ns"],
            "outer_after_covers_child_process_clock": after >= measured["process_cpu_ns"],
            "outer_before_after_child_ready_clock": before >= ready["process_cpu_ns"],
            "checksum_exact": worker["checksum"] == sum(range(50000)) & 0xffffffff,
        }
        task.stdin.write("finish\n")
        task.stdin.flush()
        extra, stderr = task.communicate(timeout=10)
        checks.update(child_exit_zero=task.returncode == 0,
                      no_unexpected_stdout=not extra.strip(), no_stderr=not stderr.strip())
        result = {
            "schema": "pr158.g.cold-group-cpu-clock-probe.v1", "started_at_utc": started,
            "completed_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
            "scope": "One light owned Python child with one short-lived worker thread; no Nazo-State, Rust build, service, cold window or product result.",
            "source_sha256": hashlib.sha256(source).hexdigest(), "source_bytes": len(source),
            "affinity": sorted(os.sched_getaffinity(0)), "pid": task.pid,
            "clock_getcpuclockid_status": status, "clock_id": clockid.value,
            "reported_resolution_seconds": resolution_seconds,
            "resolution_not_accuracy_claim": True,
            "before_ns": before, "after_ns": after, "group_delta_ns": after-before,
            "original_child_ready": ready, "original_child_measured": measured,
            "checks": checks, "checks_passed": sum(checks.values()), "checks_total": len(checks),
            "exit_code": task.returncode, "complete": all(checks.values()),
            "cold_enabled": False, "current_hot_sampler_unchanged": True,
            "references": [
                "https://man7.org/linux/man-pages/man3/clock_getcpuclockid.3.html",
                "https://man7.org/linux/man-pages/man3/clock_gettime.3.html"
            ],
            "limit": "Validates this host's accessible group clock and retention of this joined worker only. Every future owned process must remain alive across its sampling barrier; no jiffy fallback or claim of calibrated nanosecond accuracy.",
        }
        Path(output).write_text(json.dumps(result, indent=2, sort_keys=True)+"\n")
        print(json.dumps({"proof": output, "complete": result["complete"],
                          "checks": [result["checks_passed"], result["checks_total"]],
                          "group_delta_ns": after-before, "joined_worker_cpu_ns": worker["cpu_ns"],
                          "no_product_execution": True}))
        if not result["complete"]:
            raise RuntimeError("OS clock feasibility check failed")
    finally:
        if task.poll() is None:
            task.kill()
            task.wait(timeout=10)


if __name__ == "__main__":
    if len(sys.argv) == 2 and sys.argv[1] == "child":
        child()
    elif len(sys.argv) == 2:
        parent(sys.argv[1])
    else:
        raise SystemExit("usage: cold_group_cpu_probe.py OUTPUT.json")
