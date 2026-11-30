#!/usr/bin/env python3
"""Serial fixed-plan runs; retain failures, never retry or silently change a server policy."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import signal
import shutil
import socket
import subprocess
import tempfile
import time


def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def launch(command, cpus, **kw):
    return subprocess.Popen(command, start_new_session=True,
                            preexec_fn=lambda: os.sched_setaffinity(0, cpus), **kw)


def stop(process):
    if process is not None and process.poll() is None:
        try:
            os.killpg(process.pid, signal.SIGTERM)
        except ProcessLookupError:
            return
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait(timeout=5)


def resp(port, *args):
    encoded = [str(a).encode() for a in args]
    request = b"*%d\r\n" % len(encoded) + b"".join(
        b"$%d\r\n" % len(a) + a + b"\r\n" for a in encoded)
    with socket.create_connection(("127.0.0.1", port), timeout=2) as connection:
        connection.sendall(request)
        with connection.makefile("rb") as stream:
            def read():
                line = stream.readline()
                if not line.endswith(b"\r\n"):
                    raise RuntimeError("incomplete RESP line")
                tag, value = line[:1], line[1:-2]
                if tag == b"-":
                    raise RuntimeError(value.decode(errors="replace"))
                if tag == b"+":
                    return value.decode()
                if tag == b":":
                    return int(value)
                if tag == b"$":
                    n = int(value)
                    if n < 0:
                        return None
                    payload = stream.read(n + 2)
                    if len(payload) != n + 2 or payload[-2:] != b"\r\n":
                        raise RuntimeError("incomplete RESP bulk")
                    return payload[:-2].decode()
                if tag == b"*":
                    return [read() for _ in range(int(value))]
                raise RuntimeError("unknown RESP reply")
            return read()


def memory(pid):
    result = {}
    for filename, fields in (("status", {"VmRSS:", "VmHWM:"}),
                             ("smaps_rollup", {"Rss:", "Pss:"})):
        try:
            for line in Path(f"/proc/{pid}/{filename}").read_text().splitlines():
                parts = line.split()
                if parts and parts[0] in fields:
                    result[parts[0].rstrip(":") + "_kib"] = int(parts[1])
        except (OSError, ValueError):
            result[filename + "_unavailable"] = True
    return result


def execute(row, args, identities):
    variant = row.get("variant", "candidate")
    binary = Path(getattr(args, variant + "_binary")).resolve()
    result = {"status": "error", "variant": variant, "binary": str(binary),
              "binary_sha256_before": sha(binary), "started_unix": time.time()}
    server = worker = None
    with tempfile.TemporaryDirectory(prefix="nazo-tail-", dir=args.work_dir) as temporary:
        directory = Path(temporary)
        result["scratch_directory"] = temporary
        with (directory / "server.log").open("w+") as server_log:
            try:
                if result["binary_sha256_before"] != identities[variant]:
                    raise RuntimeError("benchmark binary changed after campaign start")
                engine = row.get("engine", "nazo")
                options = {k: v for k, v in row.items() if k not in
                           {"variant", "repeat", "run_id", "durable", "note", "source_identity", "server_io_threads"}}
                workers = int(options.get("workers", 4))
                if not 1 <= workers <= 4:
                    raise ValueError("campaign workers must be in 1..4 for CPU allocation 0..3")
                options.setdefault("worker_cpus", ",".join(map(str, range(workers))))
                options.setdefault("background_cpu", 4)
                requested_cpus = {int(x) for x in str(options["worker_cpus"]).split(",")}
                if not requested_cpus.issubset(os.sched_getaffinity(0)):
                    raise ValueError("worker CPU mapping is outside this process affinity")
                options["durable_dir"] = str(directory / "embedded")
                if options.get("trace_file") == "auto":
                    trace_root = Path(args.trace_dir).resolve()
                    trace_root.mkdir(parents=True, exist_ok=True)
                    run_id = row["run_id"]
                    if not run_id or any(c not in "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_" for c in run_id):
                        raise ValueError("unsafe trace run_id")
                    options["trace_file"] = str(trace_root / (run_id + ".csv"))
                if engine in ("redis", "valkey"):
                    if not isinstance(row.get("durable", False), bool):
                        raise ValueError("durable must be a JSON boolean")
                    executable = getattr(args, engine)
                    if not executable:
                        raise ValueError(f"--{engine} is required for this row")
                    executable = str(Path(executable).resolve())
                    with socket.socket() as reservation:
                        reservation.bind(("127.0.0.1", 0))
                        port = reservation.getsockname()[1]
                    expected = {"save": "", "appendonly": "yes" if row.get("durable", False) else "no",
                                "appendfsync": "always", "no-appendfsync-on-rewrite": "no",
                                "auto-aof-rewrite-percentage": "0", "maxmemory": "0",
                                "io-threads": str(row.get("server_io_threads", 4)), "lazyfree-lazy-eviction": "no",
                                "lazyfree-lazy-expire": "no", "lazyfree-lazy-server-del": "no",
                                "lazyfree-lazy-user-del": "no", "lazyfree-lazy-user-flush": "no",
                                "replica-lazy-flush": "no"}
                    command = [executable, "--bind", "127.0.0.1", "--protected-mode", "yes",
                               "--port", str(port), "--dir", temporary, "--daemonize", "no"]
                    for key, value in expected.items():
                        command.extend(["--" + key, value])
                    version = subprocess.run([executable, "--version"], capture_output=True,
                                             text=True, timeout=10, check=True).stdout.strip()
                    result["server"] = {"binary": executable, "sha256_before": sha(executable),
                                        "version": version, "command": command, "cpus": [4, 5, 6, 7]}
                    if result["server"]["sha256_before"] != identities[engine]:
                        raise RuntimeError("server binary changed after campaign start")
                    server = launch(command, {4, 5, 6, 7}, stdout=server_log, stderr=subprocess.STDOUT)
                    result["server"]["pid"] = server.pid
                    ready_by = time.monotonic() + 10
                    while True:
                        if server.poll() is not None:
                            raise RuntimeError(f"server exited during startup: {server.returncode}")
                        if time.monotonic() >= ready_by:
                            raise RuntimeError("server readiness timeout")
                        try:
                            if resp(port, "PING") == "PONG":
                                break
                        except (OSError, RuntimeError):
                            if time.monotonic() >= ready_by:
                                raise RuntimeError("server readiness timeout")
                            time.sleep(0.05)
                    actual = resp(port, "CONFIG", "GET", *expected)
                    actual = dict(zip(actual[::2], actual[1::2]))
                    result["server"]["config_get"] = actual
                    if actual != expected:
                        raise RuntimeError(f"server config mismatch: expected {expected}, actual {actual}")
                    options["address"] = f"127.0.0.1:{port}"
                    options["server_pid"] = server.pid
                command = [str(binary)]
                for key, value in options.items():
                    command.extend(["--" + key.replace("_", "-"), str(value)])
                result["command"] = command
                worker = launch(command, set(range(8)), stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, text=True)
                try:
                    stdout, stderr = worker.communicate(timeout=120)
                except subprocess.TimeoutExpired:
                    result["timed_out"] = True
                    stop(worker)
                    stdout, stderr = worker.communicate(timeout=5)
                result.update(exit_code=worker.returncode, stderr=stderr[-4000:])
                if worker.returncode != 0 or result.get("timed_out"):
                    result["stdout_tail"] = stdout[-4000:]
                    raise RuntimeError("benchmark failed or exceeded 120 second timeout")
                result["measurement"] = json.loads(stdout)
                if "trace_file" in options:
                    trace_path = Path(options["trace_file"])
                    result["trace_receipt"] = {"path": str(trace_path), "bytes": trace_path.stat().st_size,
                                               "sha256": sha(trace_path)}
                if not result["measurement"].get("semantic_checks_pass"):
                    raise RuntimeError("benchmark semantic checks failed")
                result["status"] = "ok"
            except Exception as error:
                result["error"] = f"{type(error).__name__}: {error}"
            finally:
                stop(worker)
                if server is not None:
                    result["server"]["memory_at_end"] = memory(server.pid)
                    result["server"]["exit_code_before_stop"] = server.poll()
                    if server.poll() is not None and result["status"] == "ok":
                        result.update(status="error", error="server exited before controlled teardown")
                    result["server"]["sha256_after"] = sha(result["server"]["binary"])
                    stop(server)
                    server_log.flush()
                    server_log.seek(0)
                    result["server"]["log_tail"] = server_log.read()[-4000:]
                result["binary_sha256_after"] = sha(binary)
                if result["binary_sha256_after"] != result["binary_sha256_before"]:
                    result.update(status="error", error="benchmark binary changed during run")
                if server is not None and result["server"]["sha256_before"] != result["server"]["sha256_after"]:
                    result.update(status="error", error="server binary changed during run")
                result["elapsed_seconds"] = time.time() - result["started_unix"]
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("plan", "output", "parent-binary", "candidate-binary", "work-dir"):
        parser.add_argument("--" + name, required=True)
    for name in ("redis", "valkey"):
        parser.add_argument("--" + name)
    parser.add_argument("--take", type=int, default=0, help="maximum NEW runs; 0 means all")
    parser.add_argument("--trace-dir", default="trace-work", help="large diagnostic traces; never written during timing")
    args = parser.parse_args()
    plan = json.loads(Path(args.plan).read_text())
    if not isinstance(plan, list) or args.take < 0:
        parser.error("plan must be a JSON list; --take must be >= 0")
    fingerprint = sha(args.plan)
    ids = [str(row.get("run_id", f"run-{i:04d}")) for i, row in enumerate(plan)]
    if len(set(ids)) != len(ids) or any(row.get("variant", "candidate") not in ("parent", "candidate") for row in plan):
        parser.error("run_id must be unique; variant must be parent or candidate")
    Path(args.work_dir).mkdir(parents=True, exist_ok=True)
    output = Path(args.output)
    output.parent.mkdir(parents=True, exist_ok=True)
    done = set()
    identities = {v: sha(getattr(args, v + "_binary")) for v in ("parent", "candidate")}
    identities.update({v: sha(getattr(args, v)) for v in ("redis", "valkey") if getattr(args, v)})
    if output.exists():
        for line in output.read_text().splitlines():
            prior = json.loads(line)
            if prior.get("plan_sha256") != fingerprint:
                parser.error("output contains a different plan fingerprint; refusing to resume")
            if prior["binary_sha256_before"] != identities[prior["variant"]]:
                parser.error("benchmark binary changed since recorded run; refusing to mix sources")
            if "server" in prior and prior["server"]["sha256_before"] != identities.get(prior["plan_row"]["engine"]):
                parser.error("server binary changed since recorded run; refusing to mix sources")
            done.add(prior["run_id"])
    repo = Path(__file__).resolve().parents[2]
    git = subprocess.run(["git", "-C", str(repo), "rev-parse", "HEAD"], capture_output=True, text=True)
    source = {"runner_sha256": sha(__file__), "repository_head": git.stdout.strip(),
              "declared_source_identity": "see each plan row source_identity"}
    completed = failures = 0
    with output.open("a") as destination:
        for run_id, row in zip(ids, plan):
            if run_id in done:
                continue
            if args.take and completed >= args.take:
                break
            # Coordinate with F/P/Q and the TTL/persistence research campaigns.
            # Hold the same existing lock across setup, timing and teardown.
            queued_at = time.monotonic()
            lock_path = "/tmp/nazo-state-round5-timing.lock"
            with open(lock_path, "a") as hardware_lock:
                notice_at = queued_at + 30
                print(json.dumps({"run_id": run_id, "status": "waiting_for_shared_lock"}), flush=True)
                while True:
                    # Join the kernel wait queue instead of missing short
                    # release intervals between other queued campaigns.
                    fcntl.flock(hardware_lock, fcntl.LOCK_EX)
                    if shutil.disk_usage(args.work_dir).free >= 256 * 1024 * 1024:
                        break
                    fcntl.flock(hardware_lock, fcntl.LOCK_UN)
                    now = time.monotonic()
                    if now >= notice_at:
                        print(json.dumps({"run_id": run_id, "status": "waiting_for_workspace_space",
                                          "queued_seconds": now-queued_at}), flush=True)
                        notice_at = now + 30
                    time.sleep(0.5)
                queued_seconds = time.monotonic() - queued_at
                result = execute(row, args, identities)
                result["coordination"] = {"lock_path": lock_path, "held_for_complete_run": True,
                                          "queued_seconds": queued_seconds, "acquisition": "blocking"}
            record = {"run_id": run_id, "plan_sha256": fingerprint, "plan_row": row,
                      "source": source, **result}
            destination.write(json.dumps(record, separators=(",", ":")) + "\n")
            destination.flush()
            os.fsync(destination.fileno())
            print(json.dumps({"run_id": run_id, "status": record["status"], "error": record.get("error")}), flush=True)
            completed += 1
            failures += record["status"] != "ok"
    return int(failures > 0)


if __name__ == "__main__":
    raise SystemExit(main())
