#!/usr/bin/env python3
"""Two new-cohort fixed-ELF checkpoint profiles; no retry or event fallback."""
import argparse
from collections import Counter, defaultdict
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import time


def sha(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def save(path, value):
    Path(path).write_text(json.dumps(value, indent=2) + "\n")


class Cancelled(Exception):
    pass


def cancel(signum, _frame):
    raise Cancelled(f"received signal {signum}")


def group_alive(pgid):
    try:
        os.killpg(pgid, 0)
        return True
    except ProcessLookupError:
        return False


def observe(process, binary, inventory):
    """Inspect only this Popen's descendants; never discover by process name."""
    todo, seen = [process.pid], set()
    while todo:
        pid = todo.pop()
        if pid in seen:
            continue
        seen.add(pid)
        try:
            todo.extend(map(int, Path(f"/proc/{pid}/task/{pid}/children").read_text().split()))
            if Path(os.readlink(f"/proc/{pid}/exe")) != binary:
                continue
            for task in Path(f"/proc/{pid}/task").iterdir():
                fields = dict(line.split(":", 1) for line in (task / "status").read_text().splitlines())
                entry = inventory.setdefault(task.name, {"pid": pid, "tid": int(task.name),
                                                         "names": [], "affinities": []})
                for key, field in (("names", "Name"), ("affinities", "Cpus_allowed_list")):
                    value = fields[field].strip()
                    if value not in entry[key]:
                        entry[key].append(value)
        except (OSError, ValueError):
            pass  # A thread may exit between /proc reads; no identity is invented.


def run_owned(command, stdout, stderr, env, seconds, binary=None):
    result = {"command": command, "timeout_seconds": seconds, "started_unix": time.time(),
              "threads": {}, "timed_out": False, "cancelled": False}
    process = None
    try:
        with stdout.open("wb") as out, stderr.open("wb") as errors:
            process = subprocess.Popen(command, env=env, stdout=out, stderr=errors,
                                       start_new_session=True)
            result["owned_process_group"] = process.pid
            deadline = time.monotonic() + seconds
            while True:
                if binary is not None:
                    observe(process, binary, result["threads"])
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    result["timed_out"] = True
                    break
                try:
                    process.wait(timeout=min(0.25, remaining))
                    break
                except subprocess.TimeoutExpired:
                    pass
    except Cancelled as error:
        result.update(cancelled=True, error=str(error))
    except Exception as error:
        result["error"] = f"{type(error).__name__}: {error}"
    finally:
        # Keep cleanup itself immune to a second cancellation. Every group ID
        # comes from our own start_new_session Popen, not a name/PID search.
        handlers = {sig: signal.signal(sig, signal.SIG_IGN) for sig in (signal.SIGTERM, signal.SIGINT)}
        try:
            if process is not None:
                if group_alive(process.pid):
                    result["cleanup_signals"] = ["SIGTERM"]
                    try:
                        os.killpg(process.pid, signal.SIGTERM)
                    except ProcessLookupError:
                        pass
                    until = time.monotonic() + 2
                    while group_alive(process.pid) and time.monotonic() < until:
                        process.poll()
                        time.sleep(0.05)
                    if group_alive(process.pid):
                        result["cleanup_signals"].append("SIGKILL")
                        try:
                            os.killpg(process.pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                try:
                    process.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    result["cleanup_error"] = "owned process did not exit after SIGKILL"
                result["exit_code"] = process.returncode
                result["owned_group_gone"] = not group_alive(process.pid)
            else:
                result["owned_group_gone"] = True
        finally:
            for sig, handler in handlers.items():
                signal.signal(sig, handler)
        result["elapsed_seconds"] = time.time() - result["started_unix"]
    return result


def summarize_samples(path, threads):
    # perf's fixed field renderer prints PID/TID even when comm is omitted.
    header = re.compile(r"^\s*(\d+)/(\d+)\s+\[(\d+)\]\s+([\d.]+):\s+(\d+)\s+(.+?):\s+([0-9a-fA-F]+)\s+(.+)$")
    grouped = defaultdict(lambda: {"samples": 0, "period": 0, "unresolved": 0, "symbols": Counter()})
    unparsed, examples, lost = 0, [], []
    for line in path.open(errors="replace"):
        match = header.match(line)
        if not match:
            if "PERF_RECORD_LOST" in line or re.search(r"\blost\s+\d+", line, re.I):
                if len(lost) < 12:
                    lost.append(line.strip()[:500])
            elif re.search(r"\d+/\d+\s+\[\d+\]", line):
                unparsed += 1
                if len(examples) < 6:
                    examples.append(line.strip()[:500])
            continue  # Callchain frames do not count as extra samples.
        pid, tid, _cpu, _timestamp, period, event, _ip, tail = match.groups()
        identity = threads.get(tid, {})
        singleton = {int(a) for a in identity.get("affinities", []) if a.isdigit()}
        role = "main_preload_final" if pid == tid else "unclassified_thread"
        if pid != tid and len(singleton) == 1:
            cpu = next(iter(singleton))
            role = "worker" if cpu in range(4) else "checkpoint" if cpu == 4 else role
        symbol, _, dso = tail.rpartition(" (")
        if not symbol:
            symbol, dso = tail, "unparsed_dso"
        symbol = re.sub(r"\+0x[0-9a-fA-F]+$", "", symbol.strip())
        item = grouped[(pid, tid, role, event)]
        item["samples"] += 1
        item["period"] += int(period)
        item["unresolved"] += int("unknown" in symbol.lower() or bool(re.fullmatch(r"(?:0x)?[0-9a-fA-F]+", symbol)))
        item["symbols"][(symbol, dso.rstrip(")"))] += int(period)
    rows = []
    for (pid, tid, role, event), item in sorted(grouped.items()):
        symbols = item.pop("symbols")
        rows.append({"pid": int(pid), "tid": int(tid), "role": role, "actual_event": event,
                     **item, "top_symbols_by_exclusive_period": [
                         {"symbol": s, "dso": d, "period": p} for (s, d), p in symbols.most_common(20)]})
    return {"threads_by_event": rows, "unparsed_sample_headers": unparsed,
            "unparsed_examples": examples, "lost_event_lines": lost,
            "limits": ["Exclusive leaf-IP periods; callchains remain in raw perf data outside git.",
                       "Thread roles use observed singleton CPU affinity; unobserved roles stay unclassified.",
                       "Whole thread lifetimes include setup, warmup and cleanup; not exact cohort CPU attribution.",
                       "Software on-CPU samples cannot quantify off-CPU sync wait or cache coherence."]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("parent-binary", "candidate-binary", "work-dir", "perf", "output-dir"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--perf-libs", default="")
    args = parser.parse_args()
    if not set(range(9)).issubset(os.sched_getaffinity(0)):
        parser.error("this fixed profile needs allowed logical CPUs 0-8")
    taskset, env_program = shutil.which("taskset"), shutil.which("env")
    if not taskset or not env_program:
        parser.error("taskset and env are required")
    binaries = {v: getattr(args, v + "_binary").resolve() for v in ("parent", "candidate")}
    expected = {v: sha(binary) for v, binary in binaries.items()}
    perf = args.perf.resolve()
    perf_sha = sha(perf)
    args.work_dir.mkdir(parents=True, exist_ok=False)
    args.output_dir.mkdir(parents=True, exist_ok=False)
    env = dict(os.environ, PERF_CONFIG="/dev/null")
    if args.perf_libs:
        env["LD_LIBRARY_PATH"] = args.perf_libs
    # The target uses its original library environment, not perf's private libs.
    target_env = (["LD_LIBRARY_PATH=" + os.environ["LD_LIBRARY_PATH"]]
                  if "LD_LIBRARY_PATH" in os.environ else ["-u", "LD_LIBRARY_PATH"])
    manifest = {"schema": "u9-software-profile-v1", "cohort": "new-u9-fixed-elf-profiles",
                "runner_sha256": sha(__file__), "requested_event": "task-clock", "frequency_hz": 199,
                "call_graph": "dwarf,4096", "perf_sha256": perf_sha, "planned": ["parent", "candidate"],
                "limits": ["These new ELFs do not complete the old U8 exact-ELF profiles.",
                           "No retries, user-mode fallback or security-setting changes."], "runs": []}
    signal.signal(signal.SIGTERM, cancel)
    signal.signal(signal.SIGINT, cancel)
    for variant, binary in binaries.items():
        raw, out = args.work_dir / variant, args.output_dir / variant
        raw.mkdir()
        out.mkdir()
        run = {"variant": variant, "binary": str(binary), "binary_sha256": expected[variant],
               "raw_directory": str(raw.resolve()), "status": "not_started"}
        manifest["runs"].append(run)
        save(args.output_dir / "manifest.json", manifest)
        with open("/tmp/nazo-state-round5-timing.lock", "a") as lock:
            queued = time.monotonic()
            print(json.dumps({"profile": variant, "status": "waiting_for_shared_lock"}), flush=True)
            try:
                fcntl.flock(lock, fcntl.LOCK_EX)
            except Cancelled as error:
                run.update(status="cancelled_before_start", error=str(error))
                save(args.output_dir / "manifest.json", manifest)
                return 1
            run["queued_seconds"] = time.monotonic() - queued
            if shutil.disk_usage(raw).free < 512 * 1024 * 1024:
                run["status"] = "insufficient_space"
                save(args.output_dir / "manifest.json", manifest)
                return 1
            if sha(binary) != expected[variant] or sha(perf) != perf_sha:
                raise RuntimeError("fixed binary changed before profile")
            target = [taskset, "-c", "0-7", env_program, *target_env, str(binary),
                      "--engine", "nazo-durable", "--work", "read", "--keys", "8192",
                      "--value-bytes", "256", "--shards", "256", "--workers", "4",
                      "--rate", "50000", "--warmup-ms", "1000", "--duration-ms", "6000",
                      "--checkpoint-ms", "100", "--spin-ns", "0", "--worker-cpus", "0,1,2,3",
                      "--background-cpu", "4", "--durable-dir", str((raw / "embedded").resolve())]
            command = [taskset, "-c", "8", str(perf), "record", "--event", "task-clock", "--freq", "199",
                       "--call-graph", "dwarf,4096", "--no-buildid-cache", "--output", str((raw / "perf.data").resolve()), "--", *target]
            run["record"] = run_owned(command, out / "benchmark.stdout", out / "record.stderr", env, 55, binary)
            run["binary_sha256_after"] = sha(binary)
            run["perf_sha256_after"] = sha(perf)
            record = run["record"]
            run["status"] = "record_failed"
            if record.get("exit_code") == 0 and not record["timed_out"] and not record["cancelled"] and record["owned_group_gone"]:
                data = raw / "perf.data"
                run["raw_perf"] = {"path": str(data.resolve()), "bytes": data.stat().st_size, "sha256": sha(data)}
                prefix = [taskset, "-c", "8", str(perf)]
                # Preserve the recorded event attributes, including any implicit
                # exclude_kernel/user mode chosen by perf. Requested != actual.
                run["events"] = run_owned(prefix + ["evlist", "--input", str(data.resolve()), "--verbose"],
                                          out / "events.txt", out / "events.stderr", env, 15)
                if run["events"]["cancelled"] or not run["events"]["owned_group_gone"]:
                    run["status"] = "event_decode_interrupted"
                    save(out / "receipt.json", run)
                    save(args.output_dir / "manifest.json", manifest)
                    return 1
                report = prefix + ["report", "--input", str(data.resolve()), "--stdio", "--header", "--no-children", "--show-nr-samples", "--sort", "pid,dso,symbol", "--percent-limit", "0.5"]
                run["report"] = run_owned(report, raw / "report.txt", out / "report.stderr", env, 30)
                # Flat leaf output is deliberate: normal callchain rendering
                # puts the IP on a following line. DWARF stacks remain recorded.
                script = prefix + ["script", "--input", str(data.resolve()), "--hide-call-graph", "--show-lost-events", "--fields", "pid,tid,time,cpu,event,period,ip,sym,dso"]
                if run["report"]["owned_group_gone"] and not run["report"]["cancelled"]:
                    run["script"] = run_owned(script, raw / "samples.txt", out / "script.stderr", env, 30)
                    if run["script"].get("exit_code") == 0 and not run["script"]["timed_out"]:
                        summary = summarize_samples(raw / "samples.txt", record["threads"])
                        save(out / "samples-summary.json", summary)
                        run["status"] = ("decoded_with_unparsed" if summary["unparsed_sample_headers"]
                                         else "decoded" if summary["threads_by_event"] else "no_parsed_samples")
                text = (raw / "report.txt").read_text(errors="replace")
                (out / "report.txt").write_text("\n".join(text.splitlines()[:400]) + "\n")
                run["report_truncated"] = len(text.splitlines()) > 400
                run["reported_event_lines"] = [line.strip() for line in text.splitlines() if "event" in line.lower() or "lost" in line.lower()][:30]
                losses = re.findall(r"(?:Total\s+)?Lost Samples:\s*([\d,]+)", text, flags=re.I)
                run["reported_lost_samples"] = [int(n.replace(",", "")) for n in losses] or None
                run["decoder_errors"] = [stage for stage in ("events", "report", "script")
                                         if stage not in run or run[stage].get("exit_code") != 0
                                         or run[stage]["timed_out"] or run[stage]["cancelled"]]
                if run["decoder_errors"] and run["status"].startswith("decoded"):
                    run["status"] = "decode_incomplete"
                try:
                    measurement = json.loads((out / "benchmark.stdout").read_text())
                    run["semantic_checks_pass"] = measurement.get("semantic_checks_pass")
                except (ValueError, OSError):
                    run["semantic_checks_pass"] = False
            if run["binary_sha256_after"] != expected[variant] or run["perf_sha256_after"] != perf_sha:
                run["status"] = "identity_changed"
            save(out / "receipt.json", run)
            save(args.output_dir / "manifest.json", manifest)
            print(json.dumps({"profile": variant, "status": run["status"]}), flush=True)
            if any(not run[k]["owned_group_gone"] or run[k]["cancelled"] for k in ("record", "events", "report", "script") if k in run):
                return 1
    return int(any(r["status"] != "decoded" or not r.get("semantic_checks_pass") for r in manifest["runs"]))


if __name__ == "__main__":
    raise SystemExit(main())
