#!/usr/bin/env python3
"""Serial real Nazo replication study. Import is inert; main is an execution entry."""
from __future__ import annotations

import argparse
from contextlib import ExitStack, closing
from datetime import datetime, timezone
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import selectors
import shutil
import signal
import socket
import subprocess
import sys
import time
import traceback

from build import build_all, digest, require, save
from checks import (check_continuity, check_history, check_snapshot, client_rows, info_fields,
                    key, paired_summary, schedule, verify_bytes, verify_driver, wire)

HERE = Path(__file__).resolve().parent


def utc():
    return datetime.now(timezone.utc).isoformat()


def plain(value):
    if isinstance(value, bytes):
        return value.decode("utf-8")
    if isinstance(value, list):
        return [plain(item) for item in value]
    return value


class RespError(Exception):
    pass


class Peer:
    def __init__(self, port, trace=None):
        self.socket = socket.create_connection(("127.0.0.1", port), timeout=6)
        self.socket.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.reader = self.socket.makefile("rb")
        self.trace = Path(trace).open("wb") if trace else None

    def close(self):
        self.reader.close()
        self.socket.close()
        if self.trace:
            self.trace.close()

    def read(self, count):
        data = self.reader.read(count)
        if self.trace:
            self.trace.write(data)
        require(len(data) == count, "early RESP EOF")
        return data

    def line(self):
        data = self.reader.readline(1048577)
        if self.trace:
            self.trace.write(data)
        require(len(data) <= 1048576 and data.endswith(b"\r\n"), "invalid or oversized RESP line")
        return data[:-2]

    def reply(self, depth=0):
        require(depth < 16, "RESP nesting bound")
        prefix, line = self.read(1), self.line()
        if prefix == b"+":
            return line
        if prefix == b"-":
            return RespError(line.decode("utf-8"))
        if prefix == b":":
            return int(line)
        count = int(line)
        require(-1 <= count <= 1048576, "RESP payload bound")
        if prefix == b"$":
            if count == -1:
                return None
            value = self.read(count)
            require(self.read(2) == b"\r\n", "bulk terminator")
            return value
        if prefix == b"*":
            return None if count == -1 else [self.reply(depth + 1) for _ in range(count)]
        raise RuntimeError("unsupported RESP type")

    def request(self, *arguments):
        request = wire(*arguments)
        if self.trace:
            self.trace.write(b"\n>\n" + request + b"\n<\n")
            self.trace.flush()
        self.socket.sendall(request)
        result = self.reply()
        if self.trace:
            self.trace.flush()
        return result

    def batch(self, request, expected):
        self.socket.sendall(request)
        actual = self.read(len(expected))
        self.last_batch = (request, expected, actual)
        require(actual == expected, "priming pipeline reply mismatch")


def stop(process):
    if process is not None:
        if process.poll() is None:
            os.killpg(process.pid, signal.SIGKILL)
        process.wait(timeout=5)


class Server:
    def __init__(self, binary, directory, cpu, mode, upstream=None, native=None):
        self.binary, self.directory, self.cpu = Path(binary), Path(directory), cpu
        self.mode, self.upstream = mode, upstream
        self.native = Path(native) if native else self.directory / "native"
        self.process = None
        self.files = []
        self.record = {"started_utc": utc(), "mode": mode, "cpu": cpu, "native": str(self.native), "ready": False, "complete": False}

    def __enter__(self):
        self.directory.mkdir(parents=True, exist_ok=False)
        command = [shutil.which("taskset"), "-c", str(self.cpu), str(self.binary), "127.0.0.1:0", "128"]
        if self.mode == "sync":
            command.extend((str(self.native), "sync"))
        if self.upstream is not None:
            command.extend(("--replicaof", "127.0.0.1", str(self.upstream)))
        require(command[0] is not None, "taskset is required")
        self.record["command"] = command
        for name in ("stdout", "stderr"):
            self.files.append((self.directory / (name + ".log")).open("wb"))
        try:
            self.process = subprocess.Popen(command, cwd=self.directory, stdin=subprocess.DEVNULL,
                                            stdout=self.files[0], stderr=self.files[1], start_new_session=True,
                                            env={"PATH": os.environ["PATH"], "LANG": "C.UTF-8", "RUST_BACKTRACE": "1"})
            self.record["pid"] = self.process.pid
            deadline = time.monotonic() + 30
            while time.monotonic() < deadline:
                require(self.process.poll() is None, "owned service exited during startup")
                with (self.directory / "stdout.log").open("rb") as stream:
                    first = stream.readline(1024)
                if first.endswith(b"\n"):
                    match = re.fullmatch(rb"127\.0\.0\.1:([0-9]+)\n", first)
                    require(match is not None, "service did not advertise a loopback port")
                    self.port = int(match[1])
                    require(1 <= self.port <= 65535, "service port range")
                    break
                time.sleep(.02)
            else:
                raise TimeoutError("service startup deadline")
            require(os.sched_getaffinity(self.process.pid) == {self.cpu}, "actual service affinity differs")
            actual = Path(f"/proc/{self.process.pid}/exe")
            require(actual.resolve() == self.binary.resolve() and digest(actual) == digest(self.binary), "actual server ELF differs")
            self.record.update(port=self.port, executable=str(actual.resolve()), executable_sha256=digest(actual), ready=True,
                               actual_affinity=sorted(os.sched_getaffinity(self.process.pid)), ready_utc=utc())
            save(self.directory / "process.json", self.record)
            return self
        except BaseException:
            self.__exit__(*sys.exc_info())
            raise

    def __exit__(self, error_type, *_):
        stop(self.process)
        for file in self.files:
            file.close()
        if self.process:
            self.record.update(returncode=self.process.returncode, stopped_utc=utc(), stop="SIGKILL without graceful save",
                               complete=error_type is None and self.record["ready"])
        save(self.directory / "process.json", self.record)


def snapshot(primary, replica):
    result = {"primary_info": info_fields(primary.request("INFO", "replication")),
              "primary_role": plain(primary.request("ROLE")), "primary_clients": client_rows(primary.request("CLIENT", "LIST"))}
    if replica:
        result.update(replica_info=info_fields(replica.request("INFO", "replication")),
                      replica_role=plain(replica.request("ROLE")), replica_clients=client_rows(replica.request("CLIENT", "LIST")))
    return result


def stable_history(primary, directory, mature):
    observations = []
    try:
        for _ in range(8):
            observations.append(info_fields(primary.request("INFO", "replication")))
            if len(observations) >= 2 and observations[-2]["master_repl_offset"] == observations[-1]["master_repl_offset"]:
                return check_history(observations[-2], observations[-1], mature)
        raise RuntimeError("no stable INFO history in eight read-only observations")
    finally:
        save(directory / "history-observations.json", observations)


def capacity(server, directory):
    with ExitStack() as stack:
        peers = [stack.enter_context(closing(Peer(server.port))) for _ in range(5)]
        for _ in range(2):
            require(all(peer.request("PING") == b"PONG" for peer in peers), "five-connection capacity probe")
    save(directory / "capacity.json", {"simultaneous_connections": 5, "ping_rounds": 2, "passed": True, "maxclients_argument": 128})


def prime(primary, replica, case, plan, directory):
    writes = plan["memory_priming_writes"] if case["mode"] == "memory" else 64
    transcript = hashlib.sha256()
    previous = int(info_fields(primary.request("INFO", "replication"))["master_repl_offset"])
    receipts = []
    with closing(Peer(primary.socket.getpeername()[1], directory / "priming-control.wire")) as writer:
        try:
            for begin in range(0, writes, 512):
                count = min(512, writes - begin)
                data = b"".join(wire("SET", key(index % 64), f"{index + 1:032d}") for index in range(begin, begin + count))
                transcript.update(data)
                require(len(data) < 131072, "setup window request bound")
                writer.batch(data, b"+OK\r\n" * count)
                if replica:
                    require(writer.request("WAIT", "1", "5000") == 1, "fixed priming WAIT failed")
                current = int(info_fields(primary.request("INFO", "replication"))["master_repl_offset"])
                require(0 <= current - previous <= 524288, "setup replication window bound")
                receipts.append({"writes": count, "before": previous, "after": current, "request_bytes": len(data)})
                previous = current
        except BaseException:
            if hasattr(writer, "last_batch"):
                for suffix, body in zip(("request", "expected", "response"), writer.last_batch):
                    (directory / f"failed-priming.{suffix}.bin").write_bytes(body)
            raise
        finally:
            save(directory / "fixed-priming.json", {"planned_writes": writes, "completed_writes": sum(row["writes"] for row in receipts),
                 "keys": 64, "transcript_sha256": transcript.hexdigest(), "windows": receipts})


def memory(pid):
    status = {}
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        name, _, value = line.partition(":")
        if name in {"VmRSS", "VmHWM", "VmSize", "Threads"}:
            status[name] = int(value.strip().split()[0])
    rollup = {}
    for line in Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines():
        name, _, value = line.partition(":")
        if name in {"Rss", "Pss", "Private_Clean", "Private_Dirty", "Shared_Clean", "Shared_Dirty", "Swap"}:
            rollup[name] = int(value.strip().split()[0])
    require("VmRSS" in status and "Rss" in rollup and "Pss" in rollup, "process memory accounting unavailable")
    return {"status": status, "smaps_rollup_kib": rollup}


def process_cpu(pid):
    # Linux CPUCLOCK_SCHED | CLOCK_PROCESS_CPUTIME_ID, including all process threads.
    return time.clock_gettime_ns(((~pid) << 3) | 2)


def accounting(pids, ending=False):
    names = list(pids)
    if ending:
        names.remove("controller")
        names.append("controller")
    cpu = {name: process_cpu(pids[name]) for name in names}
    return {"monotonic_ns": time.monotonic_ns(), "cpu_ns": cpu,
            "memory": {name: memory(pid) for name, pid in pids.items()},
            "proc_stat": Path("/proc/stat").read_text()}


def charges(before, after, commands):
    cpu = {name: after["cpu_ns"][name] - value for name, value in before["cpu_ns"].items()}
    require(all(value >= 0 for value in cpu.values()), "process CPU clock regressed")
    service = cpu["primary"] + cpu.get("replica", 0)
    total = sum(cpu.values())
    result = {"cpu_ns": cpu, "service_cpu_per_command": service / commands, "client_cpu_per_command": cpu["client"] / commands,
              "total_cpu_per_command": total / commands,
              "accounting_interval_seconds": (after["monotonic_ns"] - before["monotonic_ns"]) / 1e9}
    for side, measurement in (("before", before), ("after", after)):
        result[side + "_rss_kib"] = {name: entry["smaps_rollup_kib"]["Rss"] for name, entry in measurement["memory"].items()}
        result[side + "_pss_kib"] = {name: entry["smaps_rollup_kib"]["Pss"] for name, entry in measurement["memory"].items()}
        for kind in ("rss", "pss"):
            result[side + "_total_" + kind + "_kib"] = sum(result[side + "_" + kind + "_kib"].values())
    return result


class Lines:
    def __init__(self, process, path):
        self.process, self.pending = process, bytearray()
        self.log = Path(path).open("wb")
        self.selector = selectors.DefaultSelector()
        self.selector.register(process.stdout, selectors.EVENT_READ)

    def line(self, deadline):
        while b"\n" not in self.pending:
            remaining = deadline - time.monotonic()
            require(remaining > 0, "driver hard deadline reached")
            if not self.selector.select(remaining):
                raise TimeoutError("driver hard deadline reached")
            chunk = os.read(self.process.stdout.fileno(), 65536)
            self.log.write(chunk)
            self.log.flush()
            require(chunk, "driver stdout closed before required barrier/result")
            self.pending.extend(chunk)
            require(len(self.pending) <= 1048576, "driver output line bound")
        line, _, tail = self.pending.partition(b"\n")
        self.pending = bytearray(tail)
        decoded = json.loads(line)
        require(time.monotonic() <= deadline, "driver barrier arrived after the hard deadline")
        return decoded

    def close(self):
        self.selector.close()
        self.log.close()


def inventory(directory):
    return {str(path.relative_to(directory)): {"bytes": path.stat().st_size, "sha256": digest(path)}
            for path in sorted(Path(directory).rglob("*")) if path.is_file()}


def assert_idle(study_root):
    busy = []
    for path in Path("/proc").iterdir():
        if not path.name.isdigit():
            continue
        try:
            comm = (path / "comm").read_text().strip()
            executable = (path / "exe").resolve()
            frozen_actor = executable.name in {"server", "driver", "driver-tests"} and executable.is_relative_to(study_root)
            if comm in {"cargo", "rustc", "rustfmt"} or executable.name == "nazo-state-server" or frozen_actor:
                busy.append({"pid": int(path.name), "comm": comm, "executable": str(executable)})
        except (FileNotFoundError, PermissionError, ProcessLookupError):
            pass
    require(not busy, "unowned compiler/service process overlaps measurement: " + repr(busy))


def cell(case, binary, driver, directory, cpus, plan, step):
    directory.mkdir(parents=True, exist_ok=False)
    receipt = {"case": case, "started_utc": utc(), "complete": False, "server_sha256": digest(binary), "driver_sha256": digest(driver)}
    child = lines = before = after = None
    try:
        assert_idle(directory.parent.parent)
        with ExitStack() as stack:
            primary = stack.enter_context(Server(binary, directory / "primary", cpus["primary"], case["mode"]))
            follower = stack.enter_context(Server(binary, directory / "replica", cpus["replica"], case["mode"], primary.port)) if case["replica"] else None
            capacity(primary, directory / "primary")
            if follower:
                capacity(follower, directory / "replica")
            control = stack.enter_context(closing(Peer(primary.port, directory / "primary-control.wire")))
            mirror = stack.enter_context(closing(Peer(follower.port, directory / "replica-control.wire"))) if follower else None
            # Fixed ready deadline is setup, not adaptive priming or a measurement retry.
            ready_until, attempts = time.monotonic() + 20, []
            try:
                while True:
                    observed = snapshot(control, mirror)
                    attempts.append(observed)
                    try:
                        check_snapshot(observed, primary.port, follower.port if follower else None)
                        break
                    except (RuntimeError, KeyError, ValueError):
                        if time.monotonic() >= ready_until:
                            raise
                        time.sleep(.02)
            finally:
                save(directory / "attach-observations.json", attempts)
            if mirror:
                rejected = mirror.request("SET", "f-repl:readonly", "must-not-exist")
                require(isinstance(rejected, RespError) and str(rejected).startswith("READONLY"), "replica user write was not rejected")
                require(mirror.request("GET", "f-repl:readonly") is None and control.request("GET", "f-repl:readonly") is None,
                        "rejected follower write changed data")
                save(directory / "readonly.json", {"error": str(rejected), "primary_absent": True, "replica_absent": True})
            prime(control, mirror, case, plan, directory)
            receipt["history"] = stable_history(control, directory, case["replica"] and case["mode"] == "memory")
            command = [shutil.which("taskset"), "-c", str(cpus["client"]), str(driver), "run", str(primary.port),
                       str(follower.port) if follower else "none", case["workload"], case["mode"], str(directory), "frozen-v2"]
            with (directory / "driver-stderr.log").open("wb") as error_log:
                child = subprocess.Popen(command, cwd=directory, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=error_log,
                                         start_new_session=True, env={"PATH": os.environ["PATH"], "LANG": "C.UTF-8"})
                lines = Lines(child, directory / "driver-stdout.log")
                require(lines.line(time.monotonic() + 30) == {"phase": "ready"}, "driver ready barrier")
                require(os.sched_getaffinity(child.pid) == {cpus["client"]}, "actual client affinity differs")
                before_snapshot = snapshot(control, mirror)
                before_identity = check_snapshot(before_snapshot, primary.port, follower.port if follower else None)
                save(directory / "before-snapshot.json", before_snapshot)
                pids = {"controller": os.getpid(), "primary": primary.process.pid, "client": child.pid}
                if follower:
                    pids["replica"] = follower.process.pid
                receipt.update(pids=pids, client_command=command, client_affinity=sorted(os.sched_getaffinity(child.pid)))
                before = accounting(pids)
                hard_deadline = time.monotonic() + plan["max_cell_seconds"]
                child.stdin.write(b"run\n")
                child.stdin.flush()
                try:
                    require(lines.line(hard_deadline) == {"phase": "measured"}, "driver measured barrier")
                    require(time.monotonic() <= hard_deadline,
                            f"late measured barrier cannot satisfy the {plan['max_cell_seconds']}s hard deadline")
                except BaseException:
                    stop(child)
                    raise
                after = accounting(pids, ending=True)
                save(directory / "before-accounting.json", before)
                save(directory / "after-accounting.json", after)
                after_snapshot = snapshot(control, mirror)
                after_identity = check_snapshot(after_snapshot, primary.port, follower.port if follower else None)
                check_continuity(before_identity, after_identity)
                save(directory / "after-snapshot.json", after_snapshot)
                child.stdin.write(b"finish\n")
                child.stdin.flush()
                summary = lines.line(time.monotonic() + 20)
                require(child.wait(timeout=10) == 0, "driver process failed")
                require(summary == json.loads((directory / "driver-result.json").read_text()), "driver stdout/disk results differ")
                result = verify_driver(directory, case, plan)
                result.update(charges(before, after, result["data_commands"]))
                receipt.update(measurement=result, identity_before=before_identity, identity_after=after_identity,
                               continuity_verified=True, accounting_scope="all primary+follower+client+controller process threads; observers included")
                lines.close()
                lines = None
        # ExitStack has killed original processes; no graceful storage save was requested.
        if case["mode"] == "sync":
            reopened = []
            for name in ("primary", "replica") if case["replica"] else ("primary",):
                native = directory / name / "native"
                require(native.is_dir(), "native Sync store missing")
                save(directory / (name + "-native-before-reopen.json"), inventory(native))
                with Server(binary, directory / ("reopen-" + name), cpus[name], "sync", native=native) as reopened_server:
                    label = "reopen-" + name
                    logs = step(directory.name + "-" + label,
                                [str(driver), "verify", str(reopened_server.port), case["workload"],
                                 str(result["final_generation"]), str(directory), label], directory, None, 30)
                    decoded = json.loads(logs[0].read_text())
                    require(decoded == {"reopen_verified": True, "generation": result["final_generation"]}, "Sync reopen driver receipt")
                    verify_bytes(directory, label, result["final_generation"])
                    reopened.append(name)
                save(directory / (name + "-native-after-reopen.json"), inventory(native))
            receipt["sync_reopened"] = reopened
        for name in ("primary", "replica"):
            native = directory / name / "native"
            if native.exists():
                save(directory / (name + "-native-final-inventory.json"), inventory(native))
                shutil.rmtree(native)
        receipt.update(complete=True, successful_native_bytes_omitted=True, finished_utc=utc())
        return receipt
    except BaseException as error:
        receipt.update(failure=repr(error), traceback=traceback.format_exc(), failed_utc=utc())
        raise
    finally:
        stop(child)
        if lines:
            lines.close()
        if before is not None:
            save(directory / "before-accounting.json", before)
        if after is not None:
            save(directory / "after-accounting.json", after)
        save(directory / "cell.json", receipt)


def topology():
    allowed = sorted(os.sched_getaffinity(0))
    require(len(allowed) >= 4, "four logical CPUs required for fixed separate actor affinities")
    assigned = dict(zip(("primary", "replica", "client", "controller"), allowed[:4]))
    physical = {}
    for cpu in allowed:
        base = Path(f"/sys/devices/system/cpu/cpu{cpu}/topology")
        physical[str(cpu)] = {name: (base / name).read_text().strip() for name in ("physical_package_id", "core_id", "thread_siblings_list")}
    return {"allowed_cpus": allowed, "assigned_cpus": assigned, "physical_topology": physical,
            "cpuinfo": Path("/proc/cpuinfo").read_text(), "kernel": os.uname()._asdict() if hasattr(os.uname(), "_asdict") else list(os.uname()),
            "dedicated_job_not_exclusive_physical_hardware": True, "proc_stat": Path("/proc/stat").read_text()}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repository", type=Path, required=True)
    parser.add_argument("--work", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--lock", type=Path, default=Path("/tmp/pr158-research-heavy.lock"))
    arguments = parser.parse_args(argv)
    repository, work, output = (path.resolve() for path in (arguments.repository, arguments.work, arguments.output))
    require(not work.exists() and not output.exists(), "fresh work/output paths required; prior failures are never overwritten")
    output.mkdir(parents=True)
    work.mkdir(parents=True)
    plan = json.loads((HERE / "plan.json").read_text())
    state = {"started_utc": utc(), "complete": False, "ab_cells": 0, "aa_cells": 0,
             "plan": plan, "plan_sha256": digest(HERE / "plan.json"), "source_sha": subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repository, text=True).strip(),
             "scope": "new full service replication study; O3 LTO-off debug0 CGU128; six AA pairs before any AB"}
    log_counter = 0

    def step(label, command, cwd, env, timeout):
        nonlocal log_counter
        log_counter += 1
        stem = output / "steps" / f"{log_counter:04d}-{label}"
        stem.parent.mkdir(exist_ok=True)
        out, err = stem.with_suffix(".stdout.log"), stem.with_suffix(".stderr.log")
        record = {"command": list(map(str, command)), "cwd": str(cwd), "started_utc": utc(), "timeout": timeout}
        process = None
        try:
            with out.open("wb") as stdout, err.open("wb") as stderr:
                process = subprocess.Popen(command, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                                           stdout=stdout, stderr=stderr, start_new_session=True)
                record["pid"] = process.pid
                record["returncode"] = process.wait(timeout=timeout)
                require(record["returncode"] == 0, "retained command failure: " + label)
            return out, err
        except BaseException as error:
            record["failure"] = repr(error)
            raise
        finally:
            stop(process)
            record.update(finished_utc=utc(), stdout_sha256=digest(out), stderr_sha256=digest(err))
            save(stem.with_suffix(".json"), record)

    def timed_out(*_):
        raise TimeoutError(f"absolute {plan['total_seconds']}-second study deadline; retain first failure, no retry")

    try:
        arguments.lock.parent.mkdir(parents=True, exist_ok=True)
        with arguments.lock.open("a+") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            state["heavy_lock"] = str(arguments.lock)
            signal.signal(signal.SIGALRM, timed_out)
            signal.setitimer(signal.ITIMER_REAL, plan["total_seconds"])
            require(not subprocess.check_output(["git", "status", "--porcelain=v1", "--untracked-files=all"], cwd=repository).strip(),
                    "research source must be committed and clean before execution")
            manifest = step("research-manifest", [sys.executable, "-B", "tools/source_manifest.py", "check"], repository, None, 180)
            require(json.loads(manifest[0].read_text()).get("passed") is True, "research source manifest gate")
            machine = topology()
            save(output / "environment.json", machine)
            cpus = machine["assigned_cpus"]
            assert_idle(output)
            builds, driver = build_all(repository, work, output / "builds", plan, step)
            os.sched_setaffinity(0, {cpus["controller"]})
            state["controller_actual_affinity"] = sorted(os.sched_getaffinity(0))
            for phase in ("AA", "AB"):
                measurements = {case["id"]: {} for case in plan["cases"]}
                for pair, case, order in schedule(plan["cases"], plan["pairs"]):
                    pair_results = {}
                    for arm in order:
                        actual_arm = "parent" if phase == "AA" or arm == "A" else "candidate"
                        binary = Path(builds[actual_arm]["server"])
                        require(digest(binary) == builds[actual_arm]["server_sha256"], "frozen product ELF changed")
                        name = f"{phase}-{pair:02d}-{case['id']}-{arm}"
                        result = cell(case, binary, driver, output / "cells" / name, cpus, plan, step)
                        result.update(phase=phase, pair=pair, arm=arm, actual_build=actual_arm)
                        save(output / "cells" / name / "cell.json", result)
                        pair_results[arm] = result["measurement"]
                        state[phase.lower() + "_cells"] += 1
                        save(output / "study.json", state)
                    measurements[case["id"]][pair] = (pair_results["A"], pair_results["B"])
                summaries = {case["id"]: paired_summary([measurements[case["id"]][pair] for pair in range(plan["pairs"])],
                                                       plan, case["replica"]) for case in plan["cases"]}
                save(output / (phase.lower() + "-pairs.json"), summaries)
                if phase == "AA":
                    state["aa_quality_passed"] = all(summary["passed"] for summary in summaries.values())
                    require(state["aa_quality_passed"], "frozen AA median/dispersion quality gate failed: zero AB; no retry")
                else:
                    state["ab_comparison_scope"] = "raw effect ratios; AA thresholds shown for reference, not an AB adoption gate"
            state.update(complete=True, finished_utc=utc())
    except BaseException as error:
        state.update(failure=repr(error), traceback=traceback.format_exc(), failed_utc=utc())
        raise
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        save(output / "study.json", state)
        save(output / "evidence-inventory.json", inventory(output))


if __name__ == "__main__":
    main()
