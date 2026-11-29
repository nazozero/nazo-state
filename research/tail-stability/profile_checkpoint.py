#!/usr/bin/env python3
"""Capture exactly two fixed-ELF checkpoint CPU diagnostics after the campaign.

No builds, retries, user-only fallback or permission changes. Raw perf data stay
outside git. This script records profiles; decoding/causal conclusions are a
separate review. It must be explicitly invoked after the formal campaign ends.
"""

import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import time


RESEARCH = Path(__file__).resolve().parent
REPO = RESEARCH.parents[1]
WORKSPACE = REPO.parent
PROFILE_ROOT = WORKSPACE / "profile-work"
PERF = Path("/workspace/scratch/f24e11454917/toolchain/packages/usr/bin/perf")
PERF_LIBS = "/workspace/scratch/f24e11454917/toolchain/packages/usr/lib/x86_64-linux-gnu"
LOCK = Path("/tmp/nazo-state-round5-timing.lock")
ELFS = {
    "parent": "a35b63fd2946fab186f7d0c8bfe19095b396ca9ea473cee3eaab5678c208c4d8",
    "candidate": "54d037ea11ab3ad0009bb0869167ec2b1774991c2c628dc0b65c15abda93f212",
}
SOFT_TIMEOUT = 58.0
KILL_AFTER = 2.0
POLL_INTERVAL = 0.05
ROLE_POLL_LIMIT = 20.0
MIN_FREE = 512 << 20


def sha(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def file_receipt(path):
    if not path.is_file():
        return None
    return dict(path=str(path), bytes=path.stat().st_size, sha256=sha(path))


def proc_identity(pid):
    """Read only a PID reached through this invocation's owned process tree."""
    try:
        raw = Path(f"/proc/{pid}/stat").read_text()
        fields = raw[raw.rfind(")") + 2:].split()
        return dict(pid=pid, state=fields[0], ppid=int(fields[1]),
                    pgrp=int(fields[2]), start_ticks=int(fields[19]))
    except (OSError, ValueError, IndexError):
        return None


def owned_descendants(perf_pid):
    """No /proc process scan: follow only freshly verified children edges."""
    pending, seen = [perf_pid], {perf_pid}
    while pending:
        parent = pending.pop()
        try:
            children = Path(f"/proc/{parent}/task/{parent}/children").read_text().split()
        except OSError:
            continue
        for raw in children:
            child = int(raw)
            if child in seen:
                continue
            identity = proc_identity(child)
            if identity is None or identity["ppid"] != parent:
                continue
            seen.add(child)
            pending.append(child)
            yield identity


def target_matches(identity, expected_argv, binary):
    pid = identity["pid"]
    try:
        argv = [os.fsdecode(part) for part in Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0") if part]
        executable = os.readlink(f"/proc/{pid}/exe")
    except OSError:
        return None
    after = proc_identity(pid)
    if (after is None or after["start_ticks"] != identity["start_ticks"]
            or after["ppid"] != identity["ppid"]):
        return None
    if argv != expected_argv or executable != str(binary):
        return None
    return dict(identity, cmdline=argv, executable=executable)


def task_roles(target):
    pid = target["pid"]
    current = proc_identity(pid)
    if current is None or current["start_ticks"] != target["start_ticks"]:
        return [], False
    try:
        entries = list(Path(f"/proc/{pid}/task").iterdir())
    except OSError:
        return [], False
    roles = []
    for entry in entries:
        if not entry.name.isdecimal():
            continue
        try:
            fields = dict(line.split(":", 1) for line in (entry / "status").read_text().splitlines() if ":" in line)
            tid = int(fields["Pid"].strip())
            if int(fields["Tgid"].strip()) != pid or tid != int(entry.name):
                continue
            cpus = fields["Cpus_allowed_list"].strip()
        except (OSError, KeyError, ValueError):
            continue
        role = "unclassified"
        if tid == pid and cpus == "0-7":
            role = "main"
        elif tid != pid and cpus in ("0", "1", "2", "3"):
            role = "worker_cpu_" + cpus
        elif tid != pid and cpus == "4":
            role = "checkpoint"
        roles.append(dict(tid=tid, tgid=pid, name=fields.get("Name", "").strip(),
                          cpus_allowed_list=cpus, role=role))
    expected = {"main", "worker_cpu_0", "worker_cpu_1", "worker_cpu_2", "worker_cpu_3", "checkpoint"}
    complete = len(roles) == 6 and {item["role"] for item in roles} == expected
    return sorted(roles, key=lambda row: row["tid"]), complete


def observe_roles(process, expected_argv, binary, started, observation):
    deadline = min(started + ROLE_POLL_LIMIT, started + SOFT_TIMEOUT)
    while process.poll() is None and time.monotonic() < deadline:
        # Consume the entire owned tree before accepting a matching target;
        # remember wrappers too, before env/taskset exec into the fixed ELF.
        identities = list(owned_descendants(process.pid))
        for identity in identities:
            key = f"{identity['pid']}:{identity['start_ticks']}"
            observation["owned_descendants"][key] = identity
        for identity in identities:
            target = target_matches(identity, expected_argv, binary)
            if target is None:
                continue
            previous = observation.get("target")
            if previous and (previous["pid"], previous["start_ticks"]) != (target["pid"], target["start_ticks"]):
                raise RuntimeError("multiple matching owned benchmark processes")
            observation["target"] = target
            observation["tasks"], observation["complete"] = task_roles(target)
            observation["observed_after_seconds"] = time.monotonic() - started
            if observation["complete"]:
                return
        time.sleep(POLL_INTERVAL)


def live_owned_descendants(observation):
    alive = []
    for identity in observation["owned_descendants"].values():
        current = proc_identity(identity["pid"])
        if (current and current["start_ticks"] == identity["start_ticks"]
                and current["state"] not in ("Z", "X")):
            alive.append(current)
    return alive


def signal_owned(process, observation, signum):
    # Popen created a new session/process group. Never signal a guessed PID.
    try:
        os.killpg(process.pid, signum)
    except ProcessLookupError:
        pass
    for child in live_owned_descendants(observation):
        if child["pgrp"] != process.pid:
            try:
                os.kill(child["pid"], signum)
            except ProcessLookupError:
                pass


def wait_owned(process, observation, started, result):
    try:
        process.communicate(timeout=max(0, started + SOFT_TIMEOUT - time.monotonic()))
    except subprocess.TimeoutExpired:
        result["timed_out"] = True
        result["term_sent_after_seconds"] = time.monotonic() - started
        signal_owned(process, observation, signal.SIGTERM)
        try:
            process.communicate(timeout=max(0, started + SOFT_TIMEOUT + KILL_AFTER - time.monotonic()))
        except subprocess.TimeoutExpired:
            result["kill_sent_after_seconds"] = time.monotonic() - started
            signal_owned(process, observation, signal.SIGKILL)
            # Reaping is outside the sampling budget; no process is intentionally
            # allowed to keep profiling past the 60-second kill deadline.
            process.communicate(timeout=2)


def run_one(variant, output_root, work_root):
    output, work = output_root / variant, work_root / variant
    binary = (WORKSPACE / "bin" / variant).resolve()
    result = dict(schema="nazo-tail-software-profile-v1", variant=variant,
                  status="error", timed_out=False, expected_elf_sha256=ELFS[variant],
                  soft_timeout_seconds=SOFT_TIMEOUT, kill_deadline_seconds=SOFT_TIMEOUT + KILL_AFTER,
                  event="task-clock", frequency_hz=199, call_graph="dwarf,4096",
                  controller_affinity=sorted(os.sched_getaffinity(0)),
                  role_map=dict(complete=False, tasks=[], owned_descendants={},
                                poll_interval_seconds=POLL_INTERVAL,
                                maximum_poll_seconds=ROLE_POLL_LIMIT))
    observation = result["role_map"]
    process, started, output_created = None, None, False
    queued = time.monotonic()
    with LOCK.open("a+") as lock:
        fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
        result["coordination"] = dict(lock_path=str(LOCK), acquisition="blocking",
                                      queued_seconds=time.monotonic() - queued,
                                      held_for_complete_run=True)
        try:
            output.mkdir()
            output_created = True
            work.mkdir()
            free = shutil.disk_usage(work).free
            result["workspace_free_bytes_before"] = free
            if free < MIN_FREE:
                raise RuntimeError("workspace has less than 512 MiB free; diagnostic not started")
            result["binary"] = str(binary)
            result["binary_sha256_before"] = sha(binary)
            if result["binary_sha256_before"] != ELFS[variant]:
                raise RuntimeError("fixed benchmark ELF identity mismatch")
            result["perf"] = str(PERF)
            result["perf_sha256_before"] = sha(PERF)
            expected_argv = [str(binary), "--engine", "nazo-durable", "--work", "read",
                             "--keys", "8192", "--value-bytes", "256", "--shards", "256",
                             "--workers", "4", "--rate", "50000", "--warmup-ms", "1000",
                             "--duration-ms", "6000", "--checkpoint-ms", "100", "--spin-ns", "0",
                             "--worker-cpus", "0,1,2,3", "--background-cpu", "4",
                             "--durable-dir", str(work / "embedded")]
            env = os.environ.copy()
            original_ld = env.get("LD_LIBRARY_PATH")
            env["LD_LIBRARY_PATH"] = PERF_LIBS + (":" + original_ld if original_ld else "")
            env["PERF_CONFIG"] = "/dev/null"
            # Private perf libraries must not change the target's existing runtime.
            target_prefix = ["/usr/bin/env"]
            target_prefix += ["-u", "LD_LIBRARY_PATH"] if original_ld is None else ["LD_LIBRARY_PATH=" + original_ld]
            target_prefix += ["/usr/bin/taskset", "-c", "0-7"]
            command = [str(PERF), "record", "--event", "task-clock", "--freq", "199",
                       "--call-graph", "dwarf,4096", "--no-buildid-cache",
                       "--output", str(work / "perf.data"), "--"] + target_prefix + expected_argv
            result.update(command=command, target_expected_cmdline=expected_argv,
                          perf_ld_library_path=env["LD_LIBRARY_PATH"],
                          target_original_ld_library_path=original_ld,
                          stdout_storage="regular file; no unread stdout/stderr pipes")
            with (work / "harness.stdout").open("wb") as stdout, (work / "record.stderr").open("wb") as stderr:
                started = time.monotonic()
                result["started_unix"] = time.time()
                process = subprocess.Popen(command, stdout=stdout, stderr=stderr,
                                           env=env, start_new_session=True)
                result["perf_pid"] = process.pid
                observe_roles(process, expected_argv, binary, started, observation)
                # Files avoid pipe blockage even during the bounded role polling;
                # communicate is called immediately once roles are known.
                wait_owned(process, observation, started, result)
            result["exit_code"] = process.returncode
            result["elapsed_seconds"] = time.monotonic() - started
            if result["timed_out"] or process.returncode != 0:
                raise RuntimeError("profile failed or exceeded its execution budget")
            if not observation["complete"]:
                raise RuntimeError("profile captured without a complete verified thread role map")
            stdout_path = work / "harness.stdout"
            if stdout_path.stat().st_size > 2 << 20:
                raise RuntimeError("unexpectedly large harness stdout; raw retained outside git")
            raw = stdout_path.read_bytes()
            measurement = json.loads(raw)
            if not measurement.get("semantic_checks_pass"):
                raise RuntimeError("profiled workload failed semantic checks")
            if measurement.get("expected_offered") != 300000 or measurement["metrics"]["completed"] != 300000:
                raise RuntimeError("profiled workload did not complete exactly 300000 measured requests")
            (output / "harness.json").write_bytes(raw)
            result["harness_json"] = str(output / "harness.json")
            result["status"] = "captured_pending_decode"
        except KeyboardInterrupt:
            result["interrupted"] = True
            result["error"] = "interrupted; no further profile will start"
        except Exception as error:
            result["error"] = f"{type(error).__name__}: {error}"
        finally:
            if process is not None:
                if (process.poll() is None or live_owned_descendants(observation)
                        or not observation["complete"]):
                    signal_owned(process, observation, signal.SIGKILL)
                    try:
                        process.communicate(timeout=2)
                    except subprocess.TimeoutExpired:
                        result["cleanup_error"] = "owned profiler did not exit after SIGKILL"
                result["exit_code"] = process.poll()
                result["elapsed_seconds"] = time.monotonic() - started
                result["remaining_owned_descendants"] = live_owned_descendants(observation)
                # An early/abnormal profiler exit before the complete expected
                # target was observed cannot prove that no unobserved child
                # escaped. Preserve this failure and do not start run two.
                result["owned_child_exit_verified"] = (
                    process.poll() is not None and observation["complete"]
                    and not result["remaining_owned_descendants"]
                )
                if not result["owned_child_exit_verified"]:
                    result.update(status="error", cleanup_error="owned process exit or complete lineage could not be verified")
            for label, path in (("binary_sha256_after", binary), ("perf_sha256_after", PERF)):
                try:
                    result[label] = sha(path)
                except OSError as error:
                    result[label] = None
                    result.setdefault("error", str(error))
            if result.get("binary_sha256_before") != result.get("binary_sha256_after"):
                result.update(status="error", error="benchmark ELF changed or could not be verified")
            if result.get("perf_sha256_before") != result.get("perf_sha256_after"):
                result.update(status="error", error="perf ELF changed or could not be verified")
            result["raw_files"] = {}
            for name in ("perf.data", "harness.stdout", "record.stderr"):
                try:
                    result["raw_files"][name] = file_receipt(work / name)
                except OSError as error:
                    result["raw_files"][name] = dict(path=str(work / name), error=str(error))
                    result["status"] = "error"
                    result.setdefault("error", "raw artifact hash/read failed; see raw_files")
            # Preserve a valid workload document even when recording or role
            # verification fails. It remains diagnostic, not campaign evidence.
            stdout_path = work / "harness.stdout"
            if output_created and "harness_json" not in result and stdout_path.is_file():
                try:
                    if stdout_path.stat().st_size > 2 << 20:
                        raise ValueError("harness stdout exceeds the 2 MiB receipt limit")
                    raw = stdout_path.read_bytes()
                    json.loads(raw)
                    (output / "harness.json").write_bytes(raw)
                    result["harness_json"] = str(output / "harness.json")
                except (OSError, ValueError) as error:
                    result["harness_json_error"] = str(error)
            stderr_path = work / "record.stderr"
            if stderr_path.is_file():
                try:
                    size = stderr_path.stat().st_size
                    with stderr_path.open("rb") as stream:
                        stream.seek(max(0, size - 16384))
                        raw = stream.read(16384)
                    result["stderr_truncated_in_receipt"] = size > 16384
                    result["stderr"] = raw.decode(errors="replace")
                except OSError as error:
                    result["stderr_read_error"] = str(error)
                    result["status"] = "error"
            if output_created:
                (output / "receipt.json").write_text(json.dumps(result, indent=2, allow_nan=False) + "\n")
        # The full process run, timeout/cleanup and receipt hashes remain locked.
    return result


def interrupt(signum, _frame):
    raise KeyboardInterrupt(f"signal {signum}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-dir", type=Path, default=RESEARCH / "results" / "profiles")
    parser.add_argument("--work-dir", type=Path, default=PROFILE_ROOT / "tail-cpu")
    args = parser.parse_args()
    output, work = args.output_dir.resolve(), args.work_dir.resolve()
    if output.exists() or work.exists():
        parser.error("output-dir and work-dir must both be new; refusing to overwrite")
    if PROFILE_ROOT.resolve() not in work.parents:
        parser.error("work-dir must be below this workspace's profile-work directory")
    output.mkdir(parents=True)
    work.mkdir(parents=True)
    signal.signal(signal.SIGINT, interrupt)
    signal.signal(signal.SIGTERM, interrupt)
    os.sched_setaffinity(0, {8})
    summary = dict(schema="nazo-tail-profile-inventory-v1", script_sha256=sha(__file__),
                   fixed_order=["parent", "candidate"], runs=[],
                   scope="diagnostic full thread lifetimes incl warmup; not formal cohort timings",
                   raw_work_directory=str(work), output_directory=str(output))
    try:
        for variant in ("parent", "candidate"):
            record = run_one(variant, output, work)
            summary["runs"].append(dict(variant=variant, status=record["status"],
                                        receipt=str(output / variant / "receipt.json")))
            (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
            if record.get("interrupted"):
                summary["aborted"] = "interrupted run retained; no further profile started"
                break
            if record.get("cleanup_error"):
                summary["aborted"] = "owned-process teardown failed; no further profile started"
                break
    except KeyboardInterrupt:
        summary["aborted"] = "interrupted; no fallback or retry"
    finally:
        (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps(summary, indent=2))
    return int(len(summary["runs"]) != 2 or any(r["status"] != "captured_pending_decode" for r in summary["runs"]))


if __name__ == "__main__":
    raise SystemExit(main())
