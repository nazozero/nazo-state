#!/usr/bin/env python3
"""Counterbalanced tmpfs-only accounting of complete, finite probe processes (Linux)."""
import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import shlex
import subprocess
import sys
import tempfile
import threading
import time

ORDERS = (
    ("keep", "rewrite", "fold"), ("rewrite", "fold", "keep"), ("fold", "keep", "rewrite"),
    ("fold", "rewrite", "keep"), ("keep", "fold", "rewrite"), ("rewrite", "keep", "fold"),
)
SCENARIOS = ("pinned", "churn", "dense")
COUNTERS = ("read_bytes", "write_bytes", "file_sync", "dir_sync")
STOCKS = ("logical", "allocated")
PEAKS = ("peak_logical", "peak_allocated")
COLUMNS = ("phase", "ns", *COUNTERS, *STOCKS)


def signature(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def mount(path):
    options = []
    for line in Path("/proc/self/mountinfo").read_text().splitlines():
        fields = line.split()
        mountpoint = Path(fields[4].replace(r"\040", " "))
        if path.is_relative_to(mountpoint):
            split = fields.index("-")
            options.append((len(mountpoint.parts), str(mountpoint), fields[split + 1]))
    _, mountpoint, filesystem = max(options)
    return {"mountpoint": mountpoint, "type": filesystem}


def optional_read(path):
    try:
        return Path(path).read_text().strip()
    except OSError:
        return None


def profile_memory(pid, stop, result, period):
    directory = Path(f"/proc/{pid}")
    path = directory / "smaps_rollup"
    while not stop.is_set():
        try:
            for line in (directory / "status").read_text().splitlines():
                if line.startswith("VmHWM:"):
                    value = int(line.split()[1])
                    result["VmHWM"] = max(value, result.get("VmHWM", 0))
                    break
            snapshot = path.read_text()
            values = {}
            for line in snapshot.splitlines():
                label, _, tail = line.partition(":")
                if label in ("Pss", "Rss"):
                    values[label] = int(tail.split()[0])
            if len(values) == 2:
                for label, kb in values.items():
                    result[label] = max(kb, result.get(label, 0))
                result["samples"] += 1
        except OSError:
            pass
        stop.wait(period)


def execute(cmd, outdir, period):
    memory = {"samples": 0}
    with tempfile.TemporaryFile(dir=outdir) as stdout, tempfile.TemporaryFile(dir=outdir) as stderr:
        begin = time.perf_counter_ns()
        child = subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=stdout, stderr=stderr)
        stopped = threading.Event()
        sampler = threading.Thread(target=profile_memory, args=(child.pid, stopped, memory, period))
        sampler.start()
        try:
            _, status, usage = os.wait4(child.pid, 0)
            end = time.perf_counter_ns()
            child.returncode = os.waitstatus_to_exitcode(status)
        finally:
            stopped.set()
            sampler.join()
        stderr.seek(0)
        error = stderr.read(4096).decode("utf-8", errors="replace")
        if child.returncode != 0:
            raise RuntimeError(f"probe failed: {shlex.join(cmd)}\nstatus={child.returncode}\n{error}")
        own_hwm = None
        for line in error.splitlines():
            if line.startswith("probe_vm_hwm_kib="):
                own_hwm = int(line.split("=", 1)[1])
        stdout.seek(0)
        lines = stdout.read().decode("utf-8").splitlines()
    return lines, {
        "elapsed_ns": end - begin,
        "user_cpu_ns": round(usage.ru_utime * 1e9),
        "system_cpu_ns": round(usage.ru_stime * 1e9),
        "probe_exit_vmhwm_kib": own_hwm,
        "vmhwm_sample_max_kib": memory.get("VmHWM"),
        "wait4_maxrss_including_preexec_kib": usage.ru_maxrss,
        "rss_sample_max_kib": memory.get("Rss"),
        "pss_sample_max_kib": memory.get("Pss"),
        "smaps_samples": memory["samples"],
    }


def parse(lines):
    columns = None
    events = []
    for line in lines:
        if not line.strip():
            continue
        parts = line.split("\t")
        if parts[0] == "phase":
            if events or columns is not None:
                raise ValueError("TSV has a second or late header")
            columns = tuple(parts)
            if columns not in (COLUMNS, (*COLUMNS, *PEAKS)):
                raise ValueError(f"unexpected header {parts}")
            continue
        if columns is None:
            columns = (*COLUMNS, *PEAKS) if len(parts) == len(COLUMNS)+2 else COLUMNS
        if len(parts) != len(columns) or not parts[0]:
            raise ValueError(f"malformed TSV row: {line[:140]}")
        event = dict(zip(columns[1:], map(int, parts[1:]), strict=True))
        if min(event.values()) < 0:
            raise ValueError("negative counter, timestamp or space")
        for stock, peak in zip(STOCKS, PEAKS):
            if peak in event and event[peak] < event[stock]:
                raise ValueError(f"{peak} smaller than end-of-event {stock}")
        events.append((parts[0], event))
    if not events:
        raise ValueError("probe returned no phase events")
    return events


def quantiles(durations):
    values = sorted(durations)
    n = len(values)
    stats = {"n": n, "sum_ns": sum(values), "max_ns": values[-1],
             "p50_ns": values[(n-1)//2]}
    for key, minimum in (("p95_ns", 20), ("p99_ns", 100), ("p999_ns", 1000)):
        # Nearest-rank percentile uses ceil(n * (1 - 1/minimum)).
        index = n - n // minimum - 1
        stats[key] = values[index] if n >= minimum else None
    return stats



def charged_foreground(events):
    # The probe runs maintenance between requests. Charge a periodic fold to
    # the immediately preceding commit for an explicit stop-the-world budget.
    pending = None
    for phase, row in events:
        if phase in ("insert", "delete", "update"):
            if pending is not None:
                yield pending
            pending = row["ns"]
        elif phase == "fold":
            if pending is None:
                raise ValueError("scheduled fold has no preceding foreground event")
            pending += row["ns"]
        elif pending is not None:
            yield pending
            pending = None
    if pending is not None:
        yield pending


def summarize(events):
    rows = [row for _, row in events]
    summary = {col: sum(row[col] for row in rows) for col in COUNTERS}
    summary["events"] = len(rows)
    for stock, peak in zip(STOCKS, PEAKS):
        summary[f"end_{stock}"] = rows[-1][stock]
        summary[f"max_event_end_{stock}"] = max(row[stock] for row in rows)
        summary[peak] = max(row[peak] for row in rows) if all(peak in row for row in rows) else None
    return summary


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("probe", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--tmpfs", default=Path("/dev/shm"), type=Path)
    parser.add_argument("--rounds", type=int, default=128)
    parser.add_argument("--interval", type=int, default=16)
    parser.add_argument("--blocks", type=int, default=6)
    parser.add_argument("--sample-ms", type=float, default=2.0)
    parser.add_argument("--scenarios", choices=SCENARIOS, nargs="+", default=list(SCENARIOS))
    args = parser.parse_args()
    if min(args.rounds, args.interval, args.blocks) < 1 or not math.isfinite(args.sample_ms) or args.sample_ms <= 0:
        parser.error("parameters must be positive finite values")
    if len(set(args.scenarios)) != len(args.scenarios):
        parser.error("scenario supplied twice")
    return args


def main():
    args = parse_args()
    tmpfs, probe = args.tmpfs.resolve(strict=True), args.probe.resolve(strict=True)
    mount_info = mount(tmpfs)
    if mount_info["type"] != "tmpfs":
        raise SystemExit(f"data path is on {mount_info['type']}, expected tmpfs")
    runs = []
    phases = {}
    for scenario_no, scenario in enumerate(args.scenarios):
        for block in range(args.blocks):
            arms = ORDERS[(scenario_no + block) % len(ORDERS)]
            for arm in arms:
                with tempfile.TemporaryDirectory(prefix="nazo49-", dir=tmpfs) as subdir:
                    cmd = [str(probe), str(Path(subdir) / "store"), arm, scenario,
                           str(args.rounds), str(args.interval)]
                    lines, resources = execute(cmd, subdir, args.sample_ms / 1000)
                    events = parse(lines)
                per_phase = {}
                for phase, row in events:
                    key = (scenario, arm, phase)
                    phases.setdefault(key, []).append(row["ns"])
                    if phase not in per_phase:
                        per_phase[phase] = []
                    per_phase[phase].append((phase, row))
                charges = list(charged_foreground(events))
                if charges:
                    phases.setdefault((scenario, arm, "foreground_including_scheduled_fold"), []).extend(charges)
                phase_summary = {}
                for phase, rows in per_phase.items():
                    data = summarize(rows)
                    data["sum_ns"] = sum(row["ns"] for _, row in rows)
                    phase_summary[phase] = data
                runs.append({"order": len(runs)+1, "block": block+1, "scenario": scenario, "arm": arm,
                             "process": resources, "lifecycle": summarize(events), "phases": phase_summary,
                             "reopen_events": [row for name, row in events if name == "reopen"]})
    queues = {}
    for (scenario, arm, phase), times in sorted(phases.items()):
        queues.setdefault(scenario, {}).setdefault(arm, {})[phase] = quantiles(times)
    meta = {"kernel": platform.release(), "machine": platform.machine(),
            "python": platform.python_version(), "cpu_affinity": sorted(os.sched_getaffinity(0)),
            "cpu_max_at_cgroup_mount_root": optional_read("/sys/fs/cgroup/cpu.max"),
            "cgroup_membership": optional_read("/proc/self/cgroup"), "store_mount": mount_info,
            "probe_sha256": signature(probe), "harness_sha256": signature(Path(__file__)),
            "argv": sys.argv, "repeat": {"rounds": args.rounds, "interval": args.interval,
                                          "blocks": args.blocks, "scenarios": args.scenarios},
            "smaps_sample_ms": args.sample_ms}
    report = {"method": "Fresh process and store per arm. Three-arm complete blocks. Cycles of six blocks use all six permutations, balancing order and immediate carryover within each block. No explicit warm-up. All probe threads' user/system CPU from wait4. For executable RSS prefer probe_exit_vmhwm_kib if emitted. Sampled post-exec VmHWM and smaps_rollup RSS/PSS peaks are lower bounds. Linux wait4 maxrss also covers pre-exec and can reflect the Python parent footprint. Null denotes unavailable data. CPU and resource accounting includes executable startup, phase reporting, reopened state, validation and shutdown, and excludes the parent harness. Store setup inside probe counts. Per-event I/O is the probe's application accounting, independent of wait4. The derived foreground_including_scheduled_fold adds the elapsed time of each periodic stop-the-world fold to its preceding foreground transaction, excluding init, explicit reopen, and final drain; it is a workload-accounting convention. Event durations are closed-loop; pooled nearest-rank p95/p99/p999 require at least 20/100/1000 events respectively; no open-loop SLO or device inference. End-of-event filesystem maxima omit transient peaks unless explicit peak columns are present. Temporary-directory deletion by harness is outside probe.",
              "environment": meta, "runs": runs, "phase_latency": queues}
    args.output.write_text(json.dumps(report, ensure_ascii=False, separators=(",", ":")) + "\n")


if __name__ == "__main__":
    main()
