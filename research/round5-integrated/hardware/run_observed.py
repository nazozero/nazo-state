#!/usr/bin/env python3
"""Run one exploratory process tree with verified logical affinity and resources.

The output is a process-level receipt. It does not substitute for in-process
warmup/timing/latency design, physical admission, or semantic validation.
"""
import argparse
import datetime
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import time


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def git(repo, *args):
    result = subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True)
    return result.stdout.strip() if result.returncode == 0 else None


def snapshot(pid):
    try:
        text = Path(f"/proc/{pid}/smaps_rollup").read_text()
        fields = {line.split(":", 1)[0]: int(line.split(":", 1)[1].split()[0])
                  for line in text.splitlines() if ":" in line}
        status = Path(f"/proc/{pid}/status").read_text()
        values = dict(line.split(":", 1) for line in status.splitlines() if ":" in line)
        return {"pid": pid, "rss_kib": fields.get("Rss"), "pss_kib": fields.get("Pss"),
                "affinity": values.get("Cpus_allowed_list", "").strip()}
    except (OSError, ValueError):
        return None


def process_tree(root):
    found, stack = set(), [root]
    while stack:
        pid = stack.pop()
        if pid in found:
            continue
        found.add(pid)
        try:
            # Linux exposes children for each thread; a worker can spawn the server.
            for task in Path(f"/proc/{pid}/task").iterdir():
                text = (task / "children").read_text()
                stack.extend(int(value) for value in text.split())
        except OSError:
            pass
    return sorted(found)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cpus", required=True, help="logical CPU IDs, comma separated")
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--repo", type=Path, default=Path.cwd())
    parser.add_argument("--source", action="append", type=Path, default=[])
    parser.add_argument("--sample-ms", type=float, default=50)
    parser.add_argument("--timeout-seconds", type=float, default=600)
    parser.add_argument("--lock", type=Path, default=Path(tempfile.gettempdir()) / "nazo-state-round5-timing.lock")
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not command:
        raise SystemExit("a command is required after --")
    cpus = sorted(set(int(value) for value in args.cpus.split(",")))
    allowed = sorted(os.sched_getaffinity(0))
    if not cpus or not set(cpus).issubset(allowed):
        raise SystemExit("requested logical CPUs are outside current affinity")
    if args.sample_ms < 10 or args.timeout_seconds <= 0:
        raise SystemExit("sample-ms must be >= 10; timeout must be positive")
    executable = shutil.which(command[0])
    if executable is None:
        raise SystemExit(f"missing executable: {command[0]}")
    executable = Path(executable).resolve()
    command[0] = str(executable)
    sources = {str(path.resolve()): digest(path) for path in args.source}
    before = digest(executable)
    # Fail rather than silently overlap a cooperating timing campaign.
    with args.lock.open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise SystemExit("another cooperating timing campaign owns the lock")
        with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
            started = time.monotonic()
            process = subprocess.Popen(command, stdout=stdout, stderr=stderr,
                                       start_new_session=True,
                                       preexec_fn=lambda: os.sched_setaffinity(0, cpus))
            observations, known, aggregate_rss, aggregate_pss = 0, {}, 0, 0
            initial_affinity = None
            timed_out = False
            while True:
                present = []
                for pid in process_tree(process.pid):
                    value = snapshot(pid)
                    if value is None:
                        continue
                    if pid == process.pid and initial_affinity is None:
                        initial_affinity = value["affinity"]
                    present.append(value)
                    item = known.setdefault(str(pid), {"rss_peak_observed_kib": 0,
                                                       "pss_peak_observed_kib": 0,
                                                       "observed_affinity": []})
                    for field, raw in [("rss_peak_observed_kib", "rss_kib"),
                                       ("pss_peak_observed_kib", "pss_kib")]:
                        item[field] = max(item[field], value[raw] or 0)
                    if value["affinity"] not in item["observed_affinity"]:
                        item["observed_affinity"].append(value["affinity"])
                if present:
                    observations += 1
                    aggregate_rss = max(aggregate_rss, sum(p["rss_kib"] or 0 for p in present))
                    aggregate_pss = max(aggregate_pss, sum(p["pss_kib"] or 0 for p in present))
                pid, status, usage = os.wait4(process.pid, os.WNOHANG)
                if pid:
                    process.returncode = os.waitstatus_to_exitcode(status)
                    break
                if time.monotonic() - started > args.timeout_seconds:
                    timed_out = True
                    # Kill only the process group created for this invocation,
                    # including its temporary reference-server children.
                    os.killpg(process.pid, signal.SIGKILL)
                    _, status, usage = os.wait4(process.pid, 0)
                    process.returncode = os.waitstatus_to_exitcode(status)
                    break
                time.sleep(args.sample_ms / 1000)
            wall = time.monotonic() - started
            stdout.seek(0)
            stderr.seek(0)
            output = stdout.read().decode("utf-8", errors="replace")
            errors = stderr.read().decode("utf-8", errors="replace")
    after = digest(executable)
    sources_after = {path: digest(path) for path in sources}
    result = {"schema_version": 1, "classification": "exploratory; physical admission blocked",
              "captured_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
              "command": command, "git_head": git(args.repo, "rev-parse", "HEAD"),
              "git_status": git(args.repo, "status", "--porcelain"),
              "binary_sha256_before": before, "binary_sha256_after": after,
              "source_sha256_before": sources, "source_sha256_after": sources_after,
              "source_binary_binding_unchanged": before == after and sources == sources_after,
              "requested_logical_cpus": cpus, "initial_observed_affinity": initial_affinity,
              "processes": known, "resource_samples": observations, "sample_interval_ms": args.sample_ms,
              "process_tree_rss_peak_observed_kib": aggregate_rss if observations else None,
              "process_tree_pss_peak_observed_kib": aggregate_pss if observations else None,
              "memory_note": "Simultaneous process-tree sums at samples, not exact high water. RSS double counts shared pages.",
              "process_tree_completeness": "unverified; this guest has omitted known server descendants from task-children discovery",
              "memory_scope": "discovered PIDs only; short executions may only be sampled before steady state; not accepted as total memory",
              "whole_process_wall_seconds": wall, "whole_process_user_cpu_seconds": usage.ru_utime,
              "whole_process_system_cpu_seconds": usage.ru_stime,
              "wait4_maxrss_kib": usage.ru_maxrss, "minor_faults": usage.ru_minflt,
              "major_faults": usage.ru_majflt, "voluntary_context_switches": usage.ru_nvcsw,
              "involuntary_context_switches": usage.ru_nivcsw,
              "resource_scope": "wait4 spawned-child usage; includes waited descendants per Linux, initialization and teardown",
              "exit_code": process.returncode, "timed_out": timed_out,
              "stdout": output, "stderr": errors,
              "hardware_cycles": None, "hardware_instructions": None,
              "cache_misses": None, "branch_misses": None, "coherence": None,
              "wrapper_sha256": digest(__file__)}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({"output": str(args.output), "exit_code": process.returncode,
                      "binding_unchanged": result["source_binary_binding_unchanged"],
                      "resource_samples": observations}))
    raise SystemExit(process.returncode if process.returncode >= 0 else 1)


if __name__ == "__main__":
    main()
