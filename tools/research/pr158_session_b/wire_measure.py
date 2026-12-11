"""Measure an existing cyclic TCP batch with the standalone Rust wire probe.

This module owns no fixtures, commands, server process, or persistence checks.
The caller supplies one complete request batch and its exact RESP2 response,
closes its setup connection, calls ``measure_wire``, then opens a connection to
verify the final state and (for Write/Sync) ACK-then-reopen persistence. Closing
the setup connection is required when the server connection limit is one.

``args`` supplies duration (seconds), warmup_batches, max_batches, protocol,
and optionally client_cpus / batch_cycles. ``max_batches`` can override the
namespace value so the existing fixture-specific WAL cap remains authoritative.
The sample callable has the same contract as tcp_probe.sample(pid): a mapping
with cpu_ns and optional rss_kib / peak_rss_kib / pss_kib values. On Linux the
child inherits or receives the requested CPU affinity before it executes.

The caller owns ``directory``. Each invocation creates a private child directory
there and retains request/response files, SHA256 receipts and stdout/stderr on
both success and failure. The caller must retain that directory when archiving
failed experiments. Importing this module does not start any process.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
from pathlib import Path
import selectors
import subprocess
import tempfile
import time


_U64_MAX = (1 << 64) - 1
_MAX_JSON_LINE = 4 * 1024 * 1024
_ADAPTER_PATH = Path(__file__).resolve()


class WireMeasurementError(RuntimeError):
    """A failed measurement whose owned files and subprocess logs are retained."""


def _require(condition, message):
    if not condition:
        raise ValueError(message)


def _integer(name, value, minimum=0, maximum=_U64_MAX):
    _require(type(value) is int and minimum <= value <= maximum,
             f"{name} must be an integer in [{minimum}, {maximum}]")
    return value


def _positive_seconds(name, value):
    _require(type(value) in (int, float) and math.isfinite(value) and value > 0,
             f"{name} must be positive and finite")
    return float(value)


def _sha256_file(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _write_json(path, value):
    path.write_text(json.dumps(value, sort_keys=True, indent=2, allow_nan=False) + "\n",
                    encoding="utf8")


class _JsonLines:
    """Read a complete line under one deadline, retaining every received byte."""

    def __init__(self, source, transcript):
        self.fd = source.fileno()
        self.transcript = transcript
        self.pending = bytearray()
        self.selector = selectors.DefaultSelector()
        self.selector.register(self.fd, selectors.EVENT_READ)

    def record(self, data):
        self.transcript.write(data)
        self.transcript.flush()
        self.pending.extend(data)

    def read(self, timeout):
        deadline = time.monotonic() + timeout
        while True:
            newline = self.pending.find(b"\n")
            if newline >= 0:
                _require(newline <= _MAX_JSON_LINE, "wire JSON line exceeds the size limit")
                line = bytes(self.pending[:newline])
                del self.pending[:newline + 1]
                result = json.loads(line)
                _require(isinstance(result, dict), "wire stdout line must be a JSON object")
                return result
            _require(len(self.pending) <= _MAX_JSON_LINE, "wire JSON line exceeds the size limit")
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not self.selector.select(remaining):
                raise TimeoutError("wire probe did not emit a complete JSON line before its deadline")
            data = os.read(self.fd, 65536)
            if not data:
                raise EOFError("wire probe closed stdout before its next JSON line")
            self.record(data)

    def drain_after_exit(self):
        # The child must have exited or been killed first; never wait for bytes
        # while trying to preserve the original failure and its diagnostics.
        os.set_blocking(self.fd, False)
        while True:
            try:
                data = os.read(self.fd, 65536)
            except BlockingIOError:
                break
            if not data:
                break
            self.record(data)
        result = bytes(self.pending)
        self.pending.clear()
        return result

    def close(self):
        self.selector.close()


def _validate_ready(ready, request, response, duration_ms, warmup, cap, commands_per_batch):
    wanted = {"phase": "ready", "protocol": 2, "request_bytes": len(request),
              "response_bytes": len(response), "duration_ms": duration_ms,
              "warmup_batches": warmup, "max_batches": cap,
              "commands_per_batch": commands_per_batch, "histogram_bins": 64 * 1024}
    for key, value in wanted.items():
        _require(ready.get(key) == value, f"unexpected ready field {key}: {ready.get(key)!r}")
    _integer("warmup_ns", ready.get("warmup_ns"))
    _require(type(ready.get("debug_assertions")) is bool, "missing Rust build-mode observation")


def _validate_finished(finished, request, response, duration_ms, warmup, cap, commands_per_batch):
    _require(finished.get("phase") == "finished" and finished.get("protocol") == 2,
             "wire probe did not finish a RESP2 measurement")
    batches = _integer("batches", finished.get("batches"), 1, cap)
    commands = batches * commands_per_batch
    wanted = {"commands": commands, "sample_count": batches,
              "commands_per_batch": commands_per_batch,
              "request_bytes_per_batch": len(request), "response_bytes_per_batch": len(response),
              "response_bytes_verified": len(response) * batches,
              "warmup_response_bytes_verified": len(response) * warmup,
              "all_response_bytes_verified": True, "batch_cap": cap,
              "batch_cap_reached": batches == cap, "warmup_batches": warmup,
              "latency_bound": "histogram_upper", "nearest_rank_percentiles": True,
              "minimum_batches_enforced": False, "p99_resolution_limited": batches < 100}
    for key, value in wanted.items():
        _require(finished.get(key) == value,
                 f"unexpected finished field {key}: {finished.get(key)!r}")
    elapsed_ns = _integer("elapsed_ns", finished.get("elapsed_ns"), 1)
    seconds = _positive_seconds("seconds", finished.get("seconds"))
    _require(math.isclose(seconds, elapsed_ns / 1e9, rel_tol=1e-12),
             "elapsed seconds and nanoseconds disagree")
    _require(math.isclose(finished.get("commands_per_second", 0), commands / seconds, rel_tol=1e-12),
             "wire throughput and command count disagree")
    met_duration = elapsed_ns >= duration_ms * 1_000_000
    _require(finished.get("duration_target_met") is met_duration,
             "wire duration-target flag disagrees with elapsed time")
    _require(finished.get("stop_reason") == ("duration" if met_duration else "batch_cap"),
             "unexpected wire stop reason")
    _require(met_duration or batches == cap, "wire measurement stopped before duration or cap")
    histogram = finished.get("histogram_upper_ns")
    _require(isinstance(histogram, list) and 0 < len(histogram) <= 64 * 1024,
             "missing fixed-histogram observations")
    previous = -1
    total = 0
    for item in histogram:
        _require(isinstance(item, list) and len(item) == 2, "invalid histogram bin")
        bound = _integer("histogram upper ns", item[0])
        count = _integer("histogram count", item[1], 1, batches)
        _require(bound > previous, "histogram bounds must be strictly increasing")
        previous = bound
        total += count
    _require(total == batches, "histogram does not contain every measured batch")
    for percent in (50, 99):
        rank = (batches * percent + 99) // 100
        for upper, count in histogram:
            rank -= count
            if rank <= 0:
                expected = upper / 1000
                break
        _require(math.isclose(finished.get(f"batch_p{percent}_upper_us", -1), expected,
                              rel_tol=1e-12, abs_tol=1e-12),
                 f"P{percent} does not match the histogram upper bound")
    cpu = finished.get("client_cpu_ns")
    if cpu is not None:
        _integer("client_cpu_ns", cpu)
        _require(math.isclose(finished.get("client_cpu_ns_per_command", -1), cpu / commands,
                              rel_tol=1e-12, abs_tol=1e-12),
                 "client CPU accounting disagrees with command count")
    else:
        _require(finished.get("client_cpu_ns_per_command") is None,
                 "unsupported process CPU clock must remain null")


def measure_wire(binary, port, request, response, args, sample, server_pid, directory, *,
                 commands_per_batch, max_batches=None, client_cpus=None,
                 startup_timeout=60.0, completion_timeout=None):
    """Return tcp_probe-compatible performance fields for a frozen RESP2 batch.

    All measured exchange work and client CPU accounting happen in Rust. P50 /
    P99 are nearest-rank *upper bounds* from the existing driver's histogram,
    exposed under both the old ``batch_p*_us`` keys and explicit upper-bound
    keys. Final-state, TTL, no-evict and recovery verification remain the caller's
    responsibility; this helper never claims those checks were performed.
    """
    binary = Path(binary).resolve(strict=True)
    directory = Path(directory).resolve(strict=True)
    _require(binary.is_file() and directory.is_dir(), "binary and owned directory must exist")
    _require(getattr(args, "protocol", 2) == 2,
             "wire_probe opens RESP2 connections; keep RESP3 correctness in the outer driver")
    _require(type(request) is bytes and type(response) is bytes and request and response,
             "request and response must be nonempty frozen bytes")
    _require(callable(sample), "sample must accept the server PID and return CPU / memory observations")
    port = _integer("port", port, 1, 65535)
    server_pid = _integer("server_pid", server_pid, 1)
    commands_per_batch = _integer("commands_per_batch", commands_per_batch, 1)
    duration = _positive_seconds("duration", args.duration)
    duration_ms = _integer("duration_ms", math.ceil(duration * 1000), 1)
    warmup = _integer("warmup_batches", args.warmup_batches)
    cap = _integer("max_batches", args.max_batches if max_batches is None else max_batches, 1)
    _require(cap * commands_per_batch <= _U64_MAX, "command count exceeds the Rust driver bound")
    startup_timeout = _positive_seconds("startup_timeout", startup_timeout)
    completion_timeout = _positive_seconds(
        "completion_timeout", max(60.0, duration + 35) if completion_timeout is None else completion_timeout)
    requested_cpus = getattr(args, "client_cpus", None) if client_cpus is None else client_cpus
    cpus = None if not requested_cpus else sorted(set(requested_cpus))
    if cpus is not None:
        _require(hasattr(os, "sched_setaffinity"), "requested CPU affinity requires sched_setaffinity")
        for cpu in cpus:
            _integer("client CPU", cpu, 0, (1 << 31) - 1)

    owned = Path(tempfile.mkdtemp(prefix="wire-probe-", dir=directory))
    request_path = owned / "request.bin"
    response_path = owned / "response.bin"
    stdout_path = owned / "stdout.log"
    stderr_path = owned / "stderr.log"
    receipt_path = owned / "receipt.json"
    request_path.write_bytes(request)
    response_path.write_bytes(response)
    command = [str(binary), str(port), str(request_path), str(response_path), str(duration_ms),
               str(warmup), str(cap), str(commands_per_batch)]
    receipt = {"status": "prepared", "argv": command, "directory": str(owned),
               "binary_sha256": _sha256_file(binary),
               "adapter_sha256": _sha256_file(_ADAPTER_PATH),
               "wire_source_sha256": (_sha256_file(_ADAPTER_PATH.with_name("wire_probe.rs"))
                                      if _ADAPTER_PATH.with_name("wire_probe.rs").is_file() else None),
               "request_sha256": hashlib.sha256(request).hexdigest(),
               "response_sha256": hashlib.sha256(response).hexdigest(),
               "request_bytes": len(request), "response_bytes": len(response),
               "request_file": str(request_path), "response_file": str(response_path),
               "stdout_file": str(stdout_path), "stderr_file": str(stderr_path),
               "server_pid": server_pid, "requested_client_cpus": cpus,
               "requested_duration_seconds": duration, "duration_ms": duration_ms,
               "startup_timeout_seconds": startup_timeout,
               "completion_timeout_seconds": completion_timeout}
    _write_json(receipt_path, receipt)
    child = None
    reader = None
    stage = "launch"
    with stdout_path.open("wb") as transcript, stderr_path.open("wb") as diagnostics:
        try:
            def affinity():
                os.sched_setaffinity(0, cpus)

            child = subprocess.Popen(command, cwd=owned, stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, stderr=diagnostics, bufsize=0,
                                     preexec_fn=affinity if cpus is not None else None)
            reader = _JsonLines(child.stdout, transcript)
            stage = "warmup / ready barrier"
            ready = reader.read(startup_timeout)
            receipt["ready"] = ready
            _validate_ready(ready, request, response, duration_ms, warmup, cap, commands_per_batch)
            _require(child.poll() is None, "wire driver exited at the ready barrier")
            actual_cpus = (sorted(os.sched_getaffinity(child.pid))
                           if hasattr(os, "sched_getaffinity") else None)
            receipt["actual_client_cpus"] = actual_cpus
            before = dict(sample(server_pid))
            receipt["server_before"] = before
            _integer("server CPU before", before.get("cpu_ns"))
            stage = "measured exchange / finished barrier"
            adapter_cpu_before = time.process_time_ns()
            barrier_started = time.monotonic_ns()
            child.stdin.write(b"\n")
            child.stdin.flush()
            finished = reader.read(completion_timeout)
            # Sample immediately while the child remains alive at barrier two.
            # Validate / render result metadata only after both service samples.
            after = dict(sample(server_pid))
            barrier_elapsed_ns = time.monotonic_ns() - barrier_started
            adapter_cpu_ns = time.process_time_ns() - adapter_cpu_before
            receipt["finished"] = finished
            receipt["server_after"] = after
            receipt["barrier_elapsed_ns"] = barrier_elapsed_ns
            receipt["adapter_cpu_ns_during_barrier"] = adapter_cpu_ns
            _integer("server CPU after", after.get("cpu_ns"))
            _require(after["cpu_ns"] >= before["cpu_ns"], "server process CPU clock moved backwards")
            _validate_finished(finished, request, response, duration_ms, warmup, cap, commands_per_batch)
            _require(child.poll() is None, "wire driver exited before the second barrier was released")
            stage = "second barrier / exit"
            child.stdin.write(b"\n")
            child.stdin.flush()
            child.stdin.close()
            code = child.wait(timeout=10)
            trailing = reader.drain_after_exit()
            _require(code == 0, f"wire driver exited with status {code}")
            _require(not trailing, "wire stdout contains data after its two JSON records")
            commands = finished["commands"]
            result = {"commands": commands, "batches": finished["batches"],
                      "sample_count": finished["sample_count"],
                      "commands_per_batch": commands_per_batch, "warmup_batches": warmup,
                      "warmup_ns": ready["warmup_ns"], "seconds": finished["seconds"],
                      "elapsed_ns": finished["elapsed_ns"],
                      "commands_per_second": finished["commands_per_second"],
                      "batch_p50_us": finished["batch_p50_upper_us"],
                      "batch_p99_us": finished["batch_p99_upper_us"],
                      "batch_p50_upper_us": finished["batch_p50_upper_us"],
                      "batch_p99_upper_us": finished["batch_p99_upper_us"],
                      "latency_bound": "histogram_upper", "nearest_rank_percentiles": True,
                      "histogram_relative_width_lt": finished["histogram_relative_width_lt"],
                      "batch_min_ns": finished["batch_min_ns"], "batch_max_ns": finished["batch_max_ns"],
                      "server_cpu_ns_per_command": (after["cpu_ns"] - before["cpu_ns"]) / commands,
                      "server_cpu_ns": after["cpu_ns"] - before["cpu_ns"],
                      "driver_cpu_ns_per_command": finished["client_cpu_ns_per_command"],
                      "client_cpu_ns": finished["client_cpu_ns"],
                      "server_memory": {key: value for key, value in after.items() if key != "cpu_ns"},
                      "server_memory_before": {key: value for key, value in before.items() if key != "cpu_ns"},
                      "duration_target_met": finished["duration_target_met"],
                      "batch_cap": cap, "batch_cap_reached": finished["batch_cap_reached"],
                      "stop_reason": finished["stop_reason"],
                      "p99_resolution_limited": finished["p99_resolution_limited"],
                      "minimum_batches_enforced": False, "response_checks": commands,
                      "all_response_bytes_verified": True,
                      "response_bytes_per_batch": len(response), "request_bytes_per_batch": len(request),
                      "response_bytes_verified": finished["response_bytes_verified"],
                      "histogram_ns": finished["histogram_upper_ns"],
                      "histogram_is_upper_bounds": True,
                      "driver": "Rust std write_all/read_exact with exact response comparison",
                      "driver_cpu_scope": "Rust measured exchange loop",
                      "server_cpu_scope": "live ready/finished barriers including boundary overhead",
                      "adapter_cpu_ns_during_barrier": adapter_cpu_ns,
                      "barrier_elapsed_ns": barrier_elapsed_ns,
                      "wire_driver_debug_assertions": ready["debug_assertions"],
                      "wire_driver_cpus": actual_cpus, "wire_driver_argv": command,
                      "wire_binary_sha256": receipt["binary_sha256"],
                      "wire_adapter_sha256": receipt["adapter_sha256"],
                      "wire_source_sha256": receipt["wire_source_sha256"],
                      "wire_request_sha256": receipt["request_sha256"],
                      "wire_response_sha256": receipt["response_sha256"],
                      "wire_duration_ms": duration_ms, "wire_receipt": str(receipt_path),
                      "wire_artifact_directory": str(owned)}
            cycles = getattr(args, "batch_cycles", None)
            if type(cycles) is int and cycles > 0 and commands_per_batch % cycles == 0:
                result["cycles_per_second"] = finished["batches"] * cycles / finished["seconds"]
            receipt.update(status="success", returncode=code, metrics=result)
            _write_json(receipt_path, receipt)
            return result
        except BaseException as error:
            if child is not None:
                if child.poll() is None:
                    child.kill()
                child.wait(timeout=10)
            if reader is not None:
                reader.drain_after_exit()
            diagnostics.flush()
            receipt.update(status="failed", stage=stage, error=repr(error),
                           returncode=child.returncode if child is not None else None)
            _write_json(receipt_path, receipt)
            if isinstance(error, (KeyboardInterrupt, SystemExit)):
                raise
            raise WireMeasurementError(
                f"wire measurement failed during {stage}: {error}; retained files: {owned}"
            ) from error
        finally:
            if reader is not None:
                reader.close()
            if child is not None:
                if child.stdin is not None and not child.stdin.closed:
                    child.stdin.close()
                if child.stdout is not None:
                    child.stdout.close()
