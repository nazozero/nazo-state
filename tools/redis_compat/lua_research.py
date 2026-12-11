#!/usr/bin/env python3
"""Run serial, paired Lua experiments under the PR158 shared resource lock.

Build identities are supplied by the caller; this runner records the actual
driver/server hashes, ordered plan, host counters and all driver histograms.
An A/A panel uses the exact same parent binaries under both labels. No sample
is removed or adjusted by that calibration. Each TCP cell owns a fresh server.
"""
import argparse
from contextlib import contextmanager
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import selectors
import shutil
import socket
import subprocess
import tempfile
import time


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def now():
    return datetime.now(timezone.utc).isoformat()


def host_counters():
    # Diagnostic reads stay outside every driver measurement. Fixed cgroup
    # root paths are labelled as such; /proc/self/cgroup records membership.
    # Missing files remain explicit and never filter or adjust observations.
    diagnostics = {}
    for path in (
        "/proc/self/cgroup", "/proc/pressure/cpu", "/proc/pressure/io",
        "/sys/fs/cgroup/cpu.stat", "/sys/fs/cgroup/cpu.max",
        "/sys/fs/cgroup/cpuset.cpus.effective",
    ):
        try:
            diagnostics[path] = {"text": Path(path).read_text()}
        except OSError as error:
            diagnostics[path] = {"error": str(error)}
    return {
        "utc": now(),
        "stat": Path("/proc/stat").read_text(),
        "loadavg": Path("/proc/loadavg").read_text().strip(),
        "meminfo": Path("/proc/meminfo").read_text(),
        "outside_timer_diagnostics": diagnostics,
    }


@contextmanager
def server(binary, directory, mode, cpus):
    command = ["taskset", "-c", cpus, str(binary), "127.0.0.1:0", "32"]
    if mode != "memory":
        command += [str(directory / "data"), mode]
    with (directory / "server.stderr").open("wb") as error:
        process = subprocess.Popen(command, cwd=directory, stdout=subprocess.PIPE, stderr=error)
        try:
            with selectors.DefaultSelector() as readiness:
                readiness.register(process.stdout, selectors.EVENT_READ)
                if not readiness.select(20):
                    raise RuntimeError("server did not announce its address within 20 seconds")
                announced = process.stdout.readline().decode().strip()
            if not announced:
                raise RuntimeError((directory / "server.stderr").read_text())
            address = announced.rsplit(" ", 1)[-1]
            port = int(address.rsplit(":", 1)[1])
            with socket.create_connection(("127.0.0.1", port), timeout=5):
                pass
            yield process, port, command
        finally:
            if process.poll() is None:
                process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
            process.stdout.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--parent-driver", type=Path, required=True)
    parser.add_argument("--candidate-driver", type=Path)
    parser.add_argument("--parent-server", type=Path)
    parser.add_argument("--candidate-server", type=Path)
    parser.add_argument("--parent-identity", type=Path)
    parser.add_argument("--candidate-identity", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--data-root", type=Path, required=True)
    parser.add_argument("--lock", type=Path, default=Path("/workspace/scratch/pr158-coordination/heavy.lock"))
    parser.add_argument("--lock-fd", type=int, help="inherit an already held lock for a continuous, serial experiment window")
    parser.add_argument("--aa", action="store_true")
    parser.add_argument("--blocks", type=int, default=5)
    parser.add_argument("--seconds", type=float, default=1)
    parser.add_argument("--min-samples", type=int, default=1000)
    parser.add_argument("--warmup-samples", type=int, default=32)
    parser.add_argument("--catalog-state", choices=("as-is", "public-command"), default="as-is")
    parser.add_argument("--paths", default="embedded,tcp")
    parser.add_argument("--modes", default="memory")
    parser.add_argument("--workloads", default="eval_const,eval_loop,evalsha_loop,fcall_const,fcall_loop,fcall_calls,fcall_gc,get")
    parser.add_argument("--server-cpus", default="0-3")
    parser.add_argument("--driver-cpus", default="4")
    parser.add_argument("--seed", type=int, default=15804)
    args = parser.parse_args()
    if args.blocks < 1 or args.seconds <= 0 or args.min_samples < 1:
        parser.error("blocks, seconds and min-samples must be positive")
    if not args.aa and args.candidate_driver is None:
        parser.error("A/B requires --candidate-driver")
    paths, modes, workloads = [value.split(",") for value in (args.paths, args.modes, args.workloads)]
    if set(paths) - {"embedded", "tcp"} or set(modes) - {"memory", "write", "sync"}:
        parser.error("invalid paths or modes")
    roles = {
        "parent": {"driver": args.parent_driver.resolve(), "server": args.parent_server.resolve() if args.parent_server else None},
        "peer": {
            "driver": (args.parent_driver if args.aa else args.candidate_driver).resolve(),
            "server": (args.parent_server if args.aa else args.candidate_server),
        },
    }
    if roles["peer"]["server"] is not None:
        roles["peer"]["server"] = roles["peer"]["server"].resolve()
    if "tcp" in paths and any(role["server"] is None for role in roles.values()):
        parser.error("TCP requires a server binary for each role")
    for role in roles.values():
        for kind in ("driver", "server"):
            if role[kind] is not None:
                role[kind + "_sha256"] = digest(role[kind])
                role[kind] = str(role[kind])
    args.lock.parent.mkdir(parents=True, exist_ok=True)
    if args.lock_fd is None:
        lock_stream = args.lock.open("a+")
    else:
        inherited = os.fstat(args.lock_fd)
        expected = args.lock.stat()
        if (inherited.st_dev, inherited.st_ino) != (expected.st_dev, expected.st_ino):
            parser.error("--lock-fd does not refer to --lock")
        lock_stream = os.fdopen(os.dup(args.lock_fd), "a+")
    with lock_stream as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print(json.dumps({"status": "resource-busy", "utc": now(), "lock": str(args.lock)}))
            return 75
        args.output.mkdir(parents=True, exist_ok=False)
        args.data_root.mkdir(parents=True, exist_ok=True)
        metadata = {
            "schema": "pr158.lua-paired-run.v1", "started": now(), "aa": args.aa,
            "catalog_state": args.catalog_state,
            "roles": roles, "arguments": {k: str(v) if isinstance(v, Path) else v for k, v in vars(args).items()},
            "hostname": platform.node(), "uname": list(platform.uname()),
            "boot_id": Path("/proc/sys/kernel/random/boot_id").read_text().strip(),
            "affinity": sorted(os.sched_getaffinity(0)),
            "cpuinfo": Path("/proc/cpuinfo").read_text(),
            "runner_sha256": digest(__file__),
            "filesystem": subprocess.check_output(["df", "-T", str(args.data_root)], text=True),
            "latency": "individual acknowledged commands, no pipelining, exact nanosecond histogram retained",
            "calibration": "same-ELF A/A is retained separately; no subtraction or adverse-sample exclusion",
            "order_contract": "shuffled cases; each canonical case alternates AB/BA across blocks; even blocks have exact within-case balance",
        }
        for label, path in (("parent", args.parent_identity), ("peer", args.parent_identity if args.aa else args.candidate_identity)):
            if path is not None:
                metadata[label + "_identity"] = json.loads(path.read_text())
        (args.output / "metadata.json").write_text(json.dumps(metadata, indent=2) + "\n")
        rng = random.Random(args.seed)
        plan = []
        cases = [(path, mode, workload) for path in paths for mode in modes for workload in workloads]
        canonical_ordinal = {case: index for index, case in enumerate(cases)}
        for block in range(args.blocks):
            shuffled = cases.copy()
            rng.shuffle(shuffled)
            for path, mode, workload in shuffled:
                ordinal = canonical_ordinal[(path, mode, workload)]
                ordered = ["parent", "peer"] if (block + ordinal) % 2 == 0 else ["peer", "parent"]
                plan.extend({"block": block, "path": path, "mode": mode, "workload": workload,
                             "catalog_state": args.catalog_state, "role": role} for role in ordered)
        (args.output / "plan.json").write_text(json.dumps(plan, indent=2) + "\n")
        with (args.output / "runs.jsonl").open("w") as raw:
            for index, cell in enumerate(plan):
                started = now()
                role = roles[cell["role"]]
                cell_root = args.output / f"cell-{index:04d}"
                cell_root.mkdir()
                before = host_counters()
                cpus = args.driver_cpus if cell["path"] == "tcp" else args.server_cpus
                command = ["taskset", "-c", cpus, role["driver"], "--path", cell["path"], "--mode", cell["mode"],
                           "--workload", cell["workload"], "--seconds", str(args.seconds), "--min-samples", str(args.min_samples),
                           "--warmup-samples", str(args.warmup_samples), "--data-root", str(args.data_root),
                           "--label", cell["role"]]
                if args.catalog_state != "as-is":
                    command += ["--catalog-state", args.catalog_state]
                server_command = None
                try:
                    if cell["path"] == "tcp":
                        with tempfile.TemporaryDirectory(prefix="pr158-d-tcp-", dir=args.data_root) as directory:
                            directory = Path(directory)
                            try:
                                with server(role["server"], directory, cell["mode"], args.server_cpus) as (process, port, server_command):
                                    command += ["--addr", f"127.0.0.1:{port}", "--pid", str(process.pid)]
                                    result = subprocess.run(command, capture_output=True, text=True, timeout=120)
                            finally:
                                if (directory / "server.stderr").exists():
                                    shutil.copyfile(directory / "server.stderr", cell_root / "server.stderr")
                    else:
                        result = subprocess.run(command, capture_output=True, text=True, timeout=120)
                    (cell_root / "driver.stdout").write_text(result.stdout)
                    (cell_root / "driver.stderr").write_text(result.stderr)
                    row = json.loads(result.stdout)
                    record = dict(cell, cell=index, started=started, finished=now(), command=command,
                                  server_command=server_command, exit_code=result.returncode, result=row,
                                  host_before=before, host_after=host_counters())
                    raw.write(json.dumps(record) + "\n")
                    raw.flush()
                    if result.returncode != 0 or row.get("status") != "ok":
                        raise RuntimeError(f"cell {index} failed; complete output retained")
                    if cell["workload"] == "fcall_retention_idle":
                        if row.get("schema") != "pr158.lua-retention-idle.v1":
                            raise RuntimeError("idle cell returned the wrong observation schema")
                        # This state probe has sixteen fill calls, no hot loop.
                        # Preserve the full record above and let its dedicated
                        # analyzer verify every reply and memory observation.
                        print(json.dumps({"cell": index, **cell,
                                          "fill_calls": len(row["calls"]),
                                          "idle_snapshots": len(row["snapshots"])}), flush=True)
                    else:
                        print(json.dumps({"cell": index, **cell, "samples": row["samples"],
                                          "throughput": row["commands_per_second"], "p99_us": row["p99_us"],
                                          "cpu_ns_per_op": row["cpu_ns_per_op"]}), flush=True)
                except Exception as error:
                    if isinstance(error, subprocess.TimeoutExpired):
                        for name, partial in (("stdout", error.stdout), ("stderr", error.stderr)):
                            if partial is not None:
                                (cell_root / ("driver." + name)).write_bytes(
                                    partial if isinstance(partial, bytes) else partial.encode())
                    (cell_root / "failure.json").write_text(json.dumps({"utc": now(), "error": repr(error), "command": command}, indent=2) + "\n")
                    raise
        (args.output / "complete.json").write_text(json.dumps({"finished": now(), "cells": len(plan), "status": "complete"}, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
