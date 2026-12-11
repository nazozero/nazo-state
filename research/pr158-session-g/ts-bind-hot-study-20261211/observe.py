#!/usr/bin/env python3
"""One isolated untimed control or one full six-pair hot cell; no implicit build."""
import argparse
from contextlib import ExitStack, closing, contextmanager
import hashlib
import io
import json
import math
import os
from pathlib import Path
import selectors
import shutil
import signal
import socket
import subprocess
import sys
import time
import traceback

from common import (bind_executable, comparison, contract, digest, executable_stat,
                    inherited_lock, load, metrics, module, read_json_line, require,
                    samples, utc, write)

VALUE_X = b"x" * 32
VALUE_Y = b"y" * 32
KEY_KV = b"g:kv"


class Context:
    def __init__(self, output):
        self.out = output.resolve()
        self.cfg = load(self.out / "run-config.json")
        self.contract = contract()
        self.m = self.contract["measurement"]
        h = load(self.out / "inherited-sources.json")
        self.h = h
        self.shared = module("g_hot_shared", h["source_v1_runner"]["local_path"])
        self.sampler = module("g_hot_sampler", h["process_sampler"]["local_path"])
        self.ts = module("g_hot_fixture", h["ts_fixture_and_measurement"]["local_path"])
        self.compat = module("g_hot_proxy", h["transparent_connection_observer"]["local_path"])
        self.wire = module("g_hot_wire", h["resp_reader"]["local_path"])
        self.builds = {arm: load(self.out / "builds" / arm / "manifest.json")
                       for arm in ("baseline", "candidate")}
        require(all(x["complete"] for x in self.builds.values()), "incomplete actual product build")
        for arm, item in self.builds.items():
            require(item["source"] == self.contract["products"][arm]["sha"] and
                    item["tree"] == self.contract["products"][arm]["tree"] and item["full_default_features"]
                    and item["profile"] == "actual-default-release-o3-thin-cgu1-debug1", "wrong source/profile in selected arm manifest")
        self.roles = self.cfg["affinity"]
        self.deadline = self.cfg["deadline_monotonic"]

    def binary(self, arm, role):
        value = self.builds[arm]["binaries"][role]
        require(executable_stat(value["path"]) == value["execution_stat"], "frozen ELF metadata changed")
        return value

    def enough_time(self):
        require(time.monotonic() + self.m["max_window_ms"] / 1000 + 2 < self.deadline,
                "global budget cannot fit a complete declared window")


@contextmanager
def server(ctx, binary, mode, cpus, storage, folder):
    """Ordinary persistence; admission=32 independent of affinity, never group mode."""
    folder.mkdir(parents=True, exist_ok=False)
    storage.mkdir(parents=True, exist_ok=True)
    argv = [binary["path"], "127.0.0.1:0", "32"]
    if mode != "memory":
        argv += [str(storage), mode]
    value = dict(argv=argv, cwd=str(storage), effective_mode=mode, connection_limit=32,
                 affinity_cpus=cpus, started_at=utc(), launch_ns=time.monotonic_ns(),
                 binary=binary, cleanup="actual SIGKILL then wait; not a power-loss simulation")
    write(folder / "command.json", value)
    child = None
    try:
        with (folder / "stderr.log").open("wb") as stderr:
            child = subprocess.Popen(argv, cwd=storage, stdout=subprocess.PIPE, stderr=stderr,
                                     text=True, preexec_fn=lambda: os.sched_setaffinity(0, cpus))
            value["pid"] = child.pid
            with selectors.DefaultSelector() as selector:
                selector.register(child.stdout, selectors.EVENT_READ)
                require(bool(selector.select(ctx.m["budgets"]["service_startup_timeout_seconds"])), "service startup timeout")
            line = child.stdout.readline()
            (folder / "stdout.log").write_text(line)
            require(child.poll() is None and line, "service exited during startup")
            port = int(line.strip().rsplit(":", 1)[1])
            value["executable"] = bind_executable(child.pid, binary)
            value["port"] = port
            value["listening_ns"] = time.monotonic_ns()
            with socket.create_connection(("127.0.0.1", port), timeout=5):
                pass
            write(folder / "started.json", value)
            yield port, child, binary
    finally:
        if child is not None:
            value["stop_requested_ns"] = time.monotonic_ns()
            if child.poll() is None:
                os.kill(child.pid, signal.SIGKILL)
                value["actual_stop_signal"] = "SIGKILL"
            value["exit_code"] = child.wait(timeout=15)
            if child.stdout:
                rest = child.stdout.read()
                with (folder / "stdout.log").open("a") as stream:
                    stream.write(rest)
                child.stdout.close()
        value.update(ended_at=utc(), ended_ns=time.monotonic_ns())
        write(folder / "completion.json", value)


def histogram(folder, raw, count):
    rows = [tuple(map(int, line.split())) for line in (folder / "histogram.txt").read_text().splitlines()]
    require(rows and len({a for a, _ in rows}) == len(rows), "empty/duplicate histogram bins")
    require(all(a >= 0 and b > 0 for a, b in rows) and rows == sorted(rows), "invalid histogram")
    require(sum(b for _, b in rows) == count, "histogram sample count mismatch")
    def quantile(percent):
        rank = (count * percent + 99) // 100
        for upper, n in rows:
            rank -= n
            if rank <= 0:
                return upper / 1000
        raise AssertionError("histogram quantile absent")
    for p in (50, 99):
        require(math.isclose(raw[f"p{p}_us"], quantile(p), rel_tol=0, abs_tol=1e-9), "raw/histogram quantile mismatch")
    return dict(path=str(folder / "histogram.txt"), **digest(folder / "histogram.txt"),
                count=count, p50_us=quantile(50), p99_us=quantile(99))


def measured_driver(ctx, binary, argv, env, cpus, processes, surface, folder):
    folder.mkdir(parents=True, exist_ok=False)
    timeout = ctx.m["budgets"]["driver_invocation_timeout_seconds"]
    end = time.monotonic() + timeout
    def remaining():
        left = end - time.monotonic()
        require(left > 0, "whole driver invocation timeout")
        return left
    command_record = dict(argv=argv, cwd=str(folder), affinity_cpus=cpus, binary=binary,
                          environment={k: env[k] for k in ("POINTS", "MIN_SAMPLES", "MAX_SAMPLES", "MAX_MS", "WARMUP_BATCHES", "HISTOGRAM", "INCREMENT") if k in env},
                          started_at=utc(), launch_ns=time.monotonic_ns(), timeout_seconds=timeout)
    write(folder / "command.json", command_record)
    child = None
    try:
        with (folder / "stderr.log").open("wb") as stderr, (folder / "stdout.log").open("w") as stdout:
            child = subprocess.Popen(argv, cwd=folder, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     stderr=stderr, text=True, bufsize=1,
                                     preexec_fn=lambda: os.sched_setaffinity(0, cpus))
            command_record["pid"] = child.pid
            require(read_json_line(child, remaining(), stdout) == {"phase": "ready"}, "missing ready barrier")
            processes = dict(processes, **{"embedded" if surface in ("native", "commands") else "client": (child, binary)})
            before = samples(ctx.sampler, processes)
            write(folder / "ready-processes.json", before)
            released = time.monotonic_ns()
            child.stdin.write("run\n"); child.stdin.flush()
            require(read_json_line(child, remaining(), stdout) == {"phase": "measured"}, "missing measured barrier")
            arrived = time.monotonic_ns()
            after = samples(ctx.sampler, processes)
            write(folder / "measured-processes.json", after)
            child.stdin.write("finish\n"); child.stdin.flush()
            raw = read_json_line(child, remaining(), stdout)
            write(folder / "driver-raw.json", raw)
            require(child.wait(timeout=remaining()) == 0, "driver failed after finish")
            trailing = child.stdout.read()
            stdout.write(trailing); stdout.flush()
            require(not trailing.strip(), "unexpected stdout after final driver record")
            command_record.update(release_ns=released, measured_barrier_ns=arrived,
                                  barrier_wall_seconds=(arrived - released) / 1e9)
    finally:
        if child is not None:
            if child.poll() is None:
                child.kill()
            command_record["exit_code"] = child.wait(timeout=15)
            for stream in (child.stdin, child.stdout):
                if stream:
                    stream.close()
        command_record.update(ended_at=utc(), ended_ns=time.monotonic_ns())
        write(folder / "completion.json", command_record)
    require(not raw["debug_assertions"] and raw["seconds"] > 0 and math.isfinite(raw["seconds"]), "invalid release timing")
    count = raw["requests"] if surface == "tcp-two-nodes" else raw["samples"]
    require(count > 0, "no completed samples")
    hist = histogram(folder, raw, count)
    denominator = raw["requests"] if surface == "tcp-two-nodes" else raw["commands"]
    require(denominator > 0, "invalid work denominator")
    computed = metrics(surface, before, after, denominator, denominator / raw["seconds"], hist["p99_us"])
    reported_rate = raw["requests_per_second"] if surface == "tcp-two-nodes" else raw["commands_per_second"]
    require(math.isclose(reported_rate, denominator / raw["seconds"], rel_tol=1e-12), "raw throughput mismatch")
    return dict(raw=raw, histogram=hist, metrics=computed, before=before, after=after,
                driver_command=command_record, cpu_scope="actual whole process CPU, loop/timer/histogram included",
                memory_scope="same-phase process snapshots; lifetime VmHWM auxiliary; no peak PSS claim")


def wal_receipt(storage, mode, budget, setup_bound=None, per_batch=None, batches=None, *, receipt_path):
    """Persist the observed file before any validation or later reopen mutation."""
    wal = storage / "state.wal"
    item = dict(mode=mode, path=str(wal), exists=wal.exists(), observed_at=utc(),
                not_a_power_loss_test=True, budget_bytes=budget, validation_passed=False)
    write(receipt_path, item)
    try:
        if wal.is_file():
            with wal.open("rb") as stream:
                item["magic_hex"] = stream.read(8).hex()
            item.update(digest(wal))
            item["stat"] = executable_stat(wal)
        if setup_bound is not None:
            item.update(source_v1_setup_bound=setup_bound, source_v1_per_batch=per_batch,
                        completed_batches=batches, calculated_bound=setup_bound + per_batch * batches)
        # This original receipt is already saved in the evidence directory
        # when a validation fails or reopening repairs/truncates the WAL.
        write(receipt_path, item)
        if mode == "memory":
            require(not item["exists"], "Memory unexpectedly created WAL")
        else:
            require("sha256" in item, "persistent observation lacks ordinary WAL")
            require(item["magic_hex"] == b"NZSTATE1".hex(), "unexpected WAL format")
            require(item["bytes"] <= budget, "WAL exceeds frozen budget")
            if setup_bound is not None:
                require(item["bytes"] <= item["calculated_bound"], "WAL exceeds independently bound source-v1 limit")
        item["validation_passed"] = True
        return item
    except BaseException as error:
        item["error"] = repr(error)
        raise
    finally:
        write(receipt_path, item)


def untimed_exchange(ctx, client, query, stem):
    """Save an attempted request and every captured byte before caller assertions."""
    request = Path(str(stem) + ".request.bin")
    response = Path(str(stem) + ".response.bin")
    receipt = Path(str(stem) + ".capture.json")
    request.write_bytes(ctx.ts.argv_wire(query))
    item = dict(request_file=str(request), request=digest(request), response_file=str(response),
                started_at=utc(), response_parse_complete=False, not_performance=True,
                request_scope="attempted full RESP request; not proof all bytes reached peer",
                response_scope="actual Tap bytes; may be a truncated response prefix",
                semantic_assertions="performed by caller after raw evidence is saved")
    client.reader.data.clear()
    write(receipt, item)
    try:
        reply, raw = ctx.ts.capture(client, query)
        item["response_parse_complete"] = True
        return reply, raw
    except BaseException as error:
        item["error"] = repr(error)
        raise
    finally:
        response.write_bytes(bytes(client.reader.data))
        item.update(response=digest(response), finished_at=utc())
        write(receipt, item)


def untimed_helper(ctx, client, stem, helper):
    """Record the unchanged verify_samples helper's actual request/response sequence.

    The helper does not use capture(), so a failing bit check or DUMP must retain
    the original Tap sequence too. This wrapper is outside every timed window.
    """
    request = Path(str(stem) + ".request.bin")
    response = Path(str(stem) + ".response.bin")
    receipt = Path(str(stem) + ".capture.json")
    request.write_bytes(b"")
    response.write_bytes(b"")
    item = dict(request_file=str(request), response_file=str(response), requests=[],
                started_at=utc(), helper_complete=False, not_performance=True,
                request_scope="concatenated attempted RESP requests, not proof of delivery",
                response_scope="actual unchanged helper Tap response sequence, possibly partial")
    client.reader.data.clear()
    original = client.request
    had_override = "request" in vars(client)
    previous_override = vars(client).get("request")

    def recorded_request(*args):
        raw = ctx.ts.argv_wire(args)
        row = dict(request_offset=request.stat().st_size, request_bytes=len(raw),
                   response_start=len(client.reader.data), response_parse_complete=False)
        item["requests"].append(row)
        with request.open("ab") as stream:
            stream.write(raw)
        write(receipt, item)
        try:
            result = original(*args)
            row["response_parse_complete"] = True
            return result
        except BaseException as error:
            row["error"] = repr(error)
            raise
        finally:
            row["response_end"] = len(client.reader.data)
            with response.open("ab") as stream:
                stream.write(client.reader.data[row["response_start"]:])
            write(receipt, item)

    write(receipt, item)
    client.request = recorded_request
    try:
        result = helper()
        item["helper_complete"] = True
        return result
    except BaseException as error:
        item["error"] = repr(error)
        raise
    finally:
        if had_override:
            client.request = previous_override
        else:
            del client.request
        # Preserve the entire actual helper sequence even for an assertion
        # between requests, and identify it as a sequence rather than one reply.
        response.write_bytes(bytes(client.reader.data))
        item.update(request=digest(request), response=digest(response), finished_at=utc())
        write(receipt, item)


def run_reopen(ctx, binary, argv, env, cpus, folder, checksum):
    folder.mkdir(parents=True, exist_ok=False)
    record = dict(argv=argv, cwd=str(folder), affinity_cpus=cpus, binary=binary, started_at=utc())
    write(folder / "command.json", record)
    child = None
    try:
        with (folder / "stderr.log").open("wb") as stderr, (folder / "stdout.log").open("wb") as stdout:
            child = subprocess.Popen(argv, cwd=folder, env=env, stdout=stdout, stderr=stderr,
                                     preexec_fn=lambda: os.sched_setaffinity(0, cpus))
            record["pid"] = child.pid
            # Reopen can exit before a /proc sample; its exact launched frozen
            # file/stat is checked independently, never invent a surviving PID.
            require(executable_stat(binary["path"]) == binary["execution_stat"], "reopen ELF changed")
            record["exit_code"] = child.wait(timeout=ctx.m["budgets"]["driver_invocation_timeout_seconds"])
        result = load(folder / "stdout.log")
        write(folder / "raw.json", result)
        require(record["exit_code"] == 0 and result == {"reopen_verified": True, "final_checksum": checksum}, "reopen mismatch")
        return result
    finally:
        if child is not None and child.poll() is None:
            child.kill(); child.wait(timeout=15)
        record.update(ended_at=utc())
        write(folder / "completion.json", record)


def kv_capture(ctx, port, workload, folder):
    """Three real untimed batches after final check, preserving X; no extra capability."""
    folder.mkdir()
    batches = []
    commands = [["GET", KEY_KV]] if workload == "kv-get" else [["SET", KEY_KV, VALUE_Y], ["SET", KEY_KV, VALUE_X]]
    expected = [["$", VALUE_X.hex()]] if workload == "kv-get" else [["+", "OK"], ["+", "OK"]]
    with closing(ctx.ts.connect(ctx.wire, port)) as client:
        for repeat in range(3):
            request, response = bytearray(), bytearray()
            observed = []
            began = time.monotonic_ns()
            rq, rp = folder / f"{repeat}.request.bin", folder / f"{repeat}.response.bin"
            for query, oracle in zip(commands, expected, strict=True):
                request.extend(ctx.ts.argv_wire(query)); rq.write_bytes(request)
                try:
                    reply, raw = ctx.ts.capture(client, query)
                except BaseException:
                    response.extend(client.reader.data); rp.write_bytes(response)
                    raise
                response.extend(raw); rp.write_bytes(response)
                observed.append(reply)
                require(reply == oracle, "KV byte control changed semantics")
            batches.append(dict(repetition=repeat, request=digest(rq), response=digest(rp),
                                request_file=str(rq), response_file=str(rp), replies=observed,
                                started_ns=began, completed_ns=time.monotonic_ns(), not_performance=True))
        reply, final_raw = untimed_exchange(ctx, client, ["GET", KEY_KV], folder / "final")
        require(reply == ["$", VALUE_X.hex()], "KV controls left wrong final state")
    write(folder / "result.json", dict(batches=batches, timed_commands_per_batch=len(commands),
        interval_denominator="sum actual command/reply frames per batch; SET is two operations",
        extra_setup_allowance="three post-measurement SET-Y/SET-X batches fit the frozen 1MiB setup allowance",
        forbidden_capabilities_used=False, no_ip_tcp_overhead_claim=True))
    require(len({(r["request"]["sha256"], r["response"]["sha256"]) for r in batches}) == 1, "KV byte controls inconsistent")
    return dict(request_bytes_per_batch=batches[0]["request"]["bytes"], response_bytes_per_batch=batches[0]["response"]["bytes"],
                repetitions=3, not_performance=True, raw_folder=str(folder))


def kv_observation(ctx, cell, arm, folder, milliseconds, *, untimed=False):
    surface, mode, workload = cell["surface"], cell["mode"], cell["workload"]
    folder.mkdir(parents=True, exist_ok=False)
    storage = folder / "state"
    storage.mkdir()
    points = cell.get("points", 1024)
    setup, batch = ctx.shared.bounds(workload, points, "source-v1")
    budget = ctx.m["persistence"]["wal_budget_mib"] * 1024 * 1024
    maximum = cell.get("maximum_samples", ctx.m["maximum_samples"]["shared_kv_driver"])
    warmup = cell.get("warmup_batches", ctx.m["warmup"]["shared_kv_driver_batches"])
    if mode != "memory":
        require(shutil.disk_usage(folder).free >= budget + 64 * 1024 * 1024, "insufficient WAL space")
        if batch:
            maximum = min(maximum, (budget - setup - warmup * batch) // batch)
    require(maximum >= cell.get("minimum_samples", 1000), "declared cap cannot reach required samples")
    binary = ctx.binary("baseline", "wire-driver") if surface == "tcp" else ctx.binary(arm, "native-driver" if surface == "native" else "commands-driver")
    env = os.environ | dict(POINTS=str(points), MIN_SAMPLES=str(cell.get("minimum_samples", 1000)),
        MAX_SAMPLES=str(maximum), MAX_MS=str(ctx.m["max_window_ms"]), WARMUP_BATCHES=str(warmup),
        HISTOGRAM=str(folder / "measurement" / "histogram.txt"), INCREMENT="1")
    try:
        phases = {}
        with ExitStack() as stack:
            port, processes = None, {}
            if surface == "tcp":
                port, child, service = stack.enter_context(server(ctx, ctx.binary(arm, "server"), mode,
                    ctx.roles["coordinator"], storage, folder / "server-initial"))
                processes = {"service": (child, service)}
                phases["service_started"] = samples(ctx.sampler, processes)
            cpus = ctx.roles["client"] if surface == "tcp" else ctx.roles["coordinator"]
            argv = [binary["path"], "tcp" if surface == "tcp" else mode,
                    str(port) if surface == "tcp" else str(storage), workload, str(milliseconds)]
            row = measured_driver(ctx, binary, argv, env, cpus, processes, surface, folder / "measurement")
            raw = row["raw"]
            require(raw["workload"] == workload and raw["final_state_verified"], "wrong KV/function response")
            require(raw["completed_batches"] == raw["samples"] + warmup and raw["samples"] <= maximum, "batch/cap mismatch")
            require(raw["minimum_samples_met"] == (raw["samples"] >= cell.get("minimum_samples", 1000))
                    and raw["time_target_met"] == (raw["seconds"] >= milliseconds / 1000), "sample/time flags disagree with raw values")
            if workload.startswith("kv-"):
                expected_batch = 1 if workload == "kv-get" else 2
                require(raw["batch_commands"] == expected_batch and raw["commands"] == raw["samples"] * expected_batch
                        and raw["primary_commands"] == raw["commands"], "actual KV command denominator mismatch")
                require(raw["hll_elements"] == 0 and raw["hll_encoding"] == "none" and raw["points"] == 0, "idle KV fixture initialized another capability")
            if surface == "tcp":
                row["wire_control"] = kv_capture(ctx, port, workload, folder / "wire-control")
                phases["after_untimed_wire_control"] = samples(ctx.sampler, processes)
        row["wal_before_reopen"] = wal_receipt(storage, mode, budget, setup, batch, raw["completed_batches"],
                                               receipt_path=folder / "wal-before-reopen.json")
        if mode != "memory":
            with ExitStack() as stack:
                if surface == "tcp":
                    port, _, _ = stack.enter_context(server(ctx, ctx.binary(arm, "server"), mode,
                        ctx.roles["coordinator"], storage, folder / "server-reopen"))
                argv = [binary["path"], "tcp" if surface == "tcp" else mode,
                        str(port) if surface == "tcp" else str(storage), workload, "1", str(raw["completed_batches"])]
                row["reopen"] = run_reopen(ctx, binary, argv, env, cpus, folder / "reopen-driver", raw["final_checksum"])
            row["wal_after_reopen"] = wal_receipt(storage, mode, budget, setup, batch, raw["completed_batches"],
                                                  receipt_path=folder / "wal-after-reopen.json")
            require(row["wal_before_reopen"]["sha256"] == row["wal_after_reopen"]["sha256"], "read-only reopen changed WAL")
        row.update(cell=cell, actual_arm=arm, binary=binary, mode=mode, maximum_samples=maximum,
                   phases=phases, not_performance=untimed,
                   valid_observation=True if untimed else bool(raw["minimum_samples_met"] and raw["time_target_met"] and raw["samples"] >= 1000),
                   persistence_scope="acknowledged final value, close/reopen same mode and directory; not power-loss")
        shutil.rmtree(storage)
        row["storage_body"] = dict(retained=False, deliberately_deleted_after_success=True,
                                   original_path=str(storage), raw_wal_stat_and_sha_retained=True)
        write(folder / "result.json", row)
        return row
    except BaseException as error:
        write(folder / "failure.json", dict(error=repr(error), cell=cell, arm=arm,
              state_preserved=str(storage), finished_at=utc()))
        (folder / "failure.log").write_text(traceback.format_exc())
        raise


def snapshot(ctx, client, indices, folder, expected=None):
    """Four fixture cohorts bit-checked, plus full DUMP and range of all six keys."""
    folder.mkdir(parents=True, exist_ok=False)
    checked = untimed_helper(ctx, client, folder / "verify-samples-helper",
                             lambda: ctx.ts.verify_samples(client, indices, ctx.m["ts_fixture"]["points"]))
    values = {}
    for index in indices:
        for key in ctx.ts.names(index):
            safe = key.replace(":", "_")
            item = {}
            for kind, query in (("dump", ["DUMP", key]), ("range", ["TS.RANGE", key, "-", "+"])):
                reply, raw = untimed_exchange(ctx, client, query, folder / (safe + "." + kind))
                require(reply[0] not in ("-", "!"), "TS snapshot error")
                path = folder / (safe + "." + kind + ".response.bin")
                item[kind] = dict(file=str(path), **digest(path))
                if expected is not None:
                    require(raw == Path(expected[key][kind]["file"]).read_bytes(), "TS snapshot differs from independent baseline: " + key + "/" + kind)
            values[key] = item
    write(folder / "result.json", dict(indices=indices, exact_timestamp_f64_checks=checked, keys=values))
    return values


def oracle(ctx, folder):
    folder.mkdir(parents=True, exist_ok=False)
    storage = folder / "state"
    with server(ctx, ctx.binary("baseline", "server"), "memory", ctx.roles["coordinator"], storage, folder / "server") as (port, child, binary):
        before = samples(ctx.sampler, {"oracle": (child, binary)})
        with closing(ctx.ts.connect(ctx.wire, port)) as client:
            ctx.ts.seed(client, list(range(4)), ctx.m["ts_fixture"]["points"])
            states = snapshot(ctx, client, list(range(4)), folder / "snapshots")
            responses = {}
            selected = {x["workload"] for x in ctx.m["cells_in_order"] if x["facet"] == "distributed-hot"}
            for name, value in ctx.ts.cases().items():
                if name not in selected:
                    continue
                query = value["command"]
                reply, raw = untimed_exchange(ctx, client, query, folder / name)
                require(reply[0] not in ("-", "!"), "baseline oracle failed")
                request, response = folder / (name + ".request.bin"), folder / (name + ".response.bin")
                responses[name] = dict(command=query, parsed=reply, request_file=str(request), response_file=str(response),
                                       request=digest(request), response=digest(response))
            after = samples(ctx.sampler, {"oracle": (child, binary)})
    shutil.rmtree(storage)
    value = dict(schema="pr158.g.ts-hot.baseline-oracle.v1", source_arm="baseline", states=states,
                 responses=responses, not_performance=True, phases=dict(started=before, seeded_and_verified=after),
                 complete=True, no_measured_coordinator_preuse=True)
    write(folder / "result.json", value)
    return value


def ts_capture(ctx, client, local_port, peer_port, workload, expected, folder):
    """Observe existing EVAL_RO, never assert old packed/v1/v2 candidate transport."""
    folder.mkdir()
    query = expected["command"]
    raw_oracle = Path(expected["response_file"]).read_bytes()
    rows = []
    with ctx.compat.CompatibilityProxy(peer_port) as proxy:
        ctx.ts.configure(client, local_port, proxy.port)
        for repeat in range(ctx.m["transport"]["untimed_repetitions_per_cell_and_observation"]):
            sub = folder / str(repeat); sub.mkdir()
            marker = len(proxy.records)
            began = time.monotonic_ns()
            request_error, transport_error = None, None
            try:
                reply, raw = ctx.ts.capture(client, query)
            except Exception as error:
                reply, raw = None, bytes(client.reader.data)
                request_error = type(error).__name__ + ": " + str(error)[:1000]
            (sub / "public.request.bin").write_bytes(ctx.ts.argv_wire(query))
            (sub / "public.response.bin").write_bytes(raw)
            try:
                records = proxy.completed(marker)
            except Exception as error:
                records = list(proxy.records[marker:])
                transport_error = type(error).__name__ + ": " + str(error)[:1000]
            connections = []
            for index, record in enumerate(sorted(records, key=lambda x: x["accepted_at_ns"])):
                rq, rp = sub / f"connection-{index}.request.bin", sub / f"connection-{index}.response.bin"
                rq.write_bytes(record["request"]); rp.write_bytes(record["response"])
                decode_error = None
                try:
                    argv = ctx.compat.frames(ctx.wire, record["request"])
                except Exception as error:
                    argv = []
                    decode_error = type(error).__name__ + ": " + str(error)[:1000]
                connections.append(dict(index=index, request_file=str(rq), response_file=str(rp),
                    request=digest(rq), response=digest(rp), command_names=[x[0].decode("ascii") for x in argv],
                    argv_hex=[[word.hex() for word in x] for x in argv],
                    accepted_at_ns=record["accepted_at_ns"], completed_at_ns=record["completed_at_ns"],
                    coordinator_endpoint=record["coordinator_endpoint"], close_events=record["close_events"], error=record["error"], decode_error=decode_error))
            item = dict(repetition=repeat, started_ns=began, completed_ns=time.monotonic_ns(), connections=connections,
                        public_request=digest(sub / "public.request.bin"), public_response=digest(sub / "public.response.bin"),
                        request_error=request_error, transport_error=transport_error,
                        active_connections_at_record=proxy.active,
                        response_scope="full original public.response.bin; decoded comparison against independent baseline", not_performance=True)
            write(sub / "result.json", item); rows.append(item)
            require(request_error is None and transport_error is None and proxy.active == 0
                    and all(not x["decode_error"] for x in connections), "incomplete/failed original byte control; available raw prefix retained")
            require(raw == raw_oracle and reply == expected["parsed"], "proxied full public response differs")
            require(len(connections) == 1 and not connections[0]["error"], "expected one actual fresh peer connection")
            words = [[bytes.fromhex(x) for x in line] for line in connections[0]["argv_hex"]]
            names = [x[0] for x in words]
            expected_names = [b"EVAL_RO"] if workload == "queryindex" else [b"MULTI", b"ACL", b"EVAL_RO", b"EXEC"]
            require(names == expected_names, "unexpected actual EVAL_RO/ACL transaction roster")
            call = words[names.index(b"EVAL_RO")]
            require(len(call) >= 6 and call[2] == b"0" and hashlib.sha256(call[1]).hexdigest() == ctx.cfg["transport_source"]["query_lua_sha256"], "EVAL_RO script/key-count differs from exact product source")
            if workload != "queryindex":
                require(words[1] == [b"ACL", b"GETUSER", b"default"], "unexpected real data-caller ACL lookup")
    ctx.ts.configure(client, local_port, peer_port)
    require(len(rows) == 3, "missing repeated byte controls")
    totals = [(sum(x["request"]["bytes"] for x in row["connections"]),
               sum(x["response"]["bytes"] for x in row["connections"])) for row in rows]
    require(len(set(totals)) == 1, "repeated peer byte totals differ")
    result = dict(repetitions=3, connections=3, peer_request_bytes_per_query=totals[0][0],
                  peer_response_bytes_per_query=totals[0][1], all_raw_records=rows,
                  timed_route="direct peer port, proxy terminated", transport="existing EVAL_RO",
                  new_tcp_stream_per_query=True, not_performance=True)
    write(folder / "result.json", result)
    return result


def ts_observation(ctx, cell, arm, folder, milliseconds):
    folder.mkdir(parents=True, exist_ok=False)
    storage = folder / "state"
    mode, workload = cell["mode"], cell["workload"]
    budget = ctx.m["persistence"]["wal_budget_mib"] * 1024 * 1024
    if mode != "memory":
        require(shutil.disk_usage(folder).free >= budget + 64 * 1024 * 1024, "insufficient two-node WAL space")
    expected = load(ctx.out / "untimed" / "oracle" / "result.json")
    require(expected["complete"] and expected["source_arm"] == "baseline", "missing independent baseline oracle")
    oracle_query = expected["responses"][workload]
    query, raw_oracle = oracle_query["command"], Path(oracle_query["response_file"]).read_bytes()
    phases = {}
    try:
        with ExitStack() as stack:
            local_port, local, lb = stack.enter_context(server(ctx, ctx.binary(arm, "server"), mode,
                ctx.roles["coordinator"], storage / "coordinator", folder / "coordinator-initial"))
            peer_port, peer, pb = stack.enter_context(server(ctx, ctx.binary(arm, "server"), mode,
                ctx.roles["peer"], storage / "peer", folder / "peer-initial"))
            processes = dict(coordinator=(local, lb), peer=(peer, pb))
            phases["services_started"] = samples(ctx.sampler, processes)
            client = stack.enter_context(closing(ctx.ts.connect(ctx.wire, local_port)))
            remote = stack.enter_context(closing(ctx.ts.connect(ctx.wire, peer_port)))
            for role, connection, indices in (("coordinator", client, [0, 2]), ("peer", remote, [1, 3])):
                ctx.ts.seed(connection, indices, ctx.m["ts_fixture"]["points"])
                snapshot(ctx, connection, indices, folder / (role + "-seed-snapshot"), expected["states"])
            phases["seeded"] = samples(ctx.sampler, processes)
            control = ts_capture(ctx, client, local_port, peer_port, workload, oracle_query, folder / "transport")
            reply, raw = untimed_exchange(ctx, client, query, folder / "direct-preflight")
            require(raw == raw_oracle and reply == oracle_query["parsed"], "direct full oracle mismatch before timing")
            phases["direct_setup_verified"] = samples(ctx.sampler, processes)
            target = folder / "measurement"
            target.mkdir()
            request, response = target / "request.bin", target / "oracle.bin"
            request.write_bytes(ctx.ts.argv_wire(query)); response.write_bytes(raw_oracle)
            # The driver directory is created by measured_driver; request/oracle
            # are adjacent immutable inputs, leaving raw measurement directory new.
            inputs = folder / "inputs"
            target.rename(inputs)
            request, response = inputs / "request.bin", inputs / "oracle.bin"
            driver = ctx.binary("baseline", "network-driver")
            argv = [driver["path"], str(local_port), str(request), str(response), str(milliseconds),
                    str(ctx.m["warmup"]["network_query_driver_ms"]), str(ctx.m["max_window_ms"]),
                    str(ctx.m["minimum_samples"]), str(ctx.m["maximum_samples"]["network_query_driver"]),
                    str(target / "histogram.txt"), "5000"]
            row = measured_driver(ctx, driver, argv, os.environ.copy(), ctx.roles["client"], processes,
                                  "tcp-two-nodes", target)
            raw = row["raw"]
            require(raw["verified_responses"] == raw["requests"] and raw["final_response_verified"], "not all complete responses verified")
            require(raw["requests"] <= ctx.m["maximum_samples"]["network_query_driver"] and
                    raw["minimum_samples_met"] == (raw["requests"] >= ctx.m["minimum_samples"]) and
                    raw["time_target_met"] == (raw["seconds"] >= milliseconds / 1000) and raw["warmup_requests"] > 0,
                    "raw network sample/time/cap flags disagree")
            require(raw["request_bytes_per_op"] == request.stat().st_size and raw["response_bytes_per_op"] == response.stat().st_size
                    and raw["request_bytes"] == raw["requests"] * request.stat().st_size
                    and raw["response_bytes"] == raw["requests"] * response.stat().st_size, "network denominators differ")
            for role, connection, indices in (("coordinator", client, [0, 2]), ("peer", remote, [1, 3])):
                snapshot(ctx, connection, indices, folder / (role + "-final-snapshot"), expected["states"])
            phases["final_state_verified"] = samples(ctx.sampler, processes)
        row["wal_before_reopen"] = {role: wal_receipt(storage / role, mode, budget,
            receipt_path=folder / (role + "-wal-before-reopen.json")) for role in ("coordinator", "peer")}
        require(sum(x.get("bytes", 0) for x in row["wal_before_reopen"].values()) <= budget, "combined two-node WAL exceeds frozen budget")
        if mode != "memory":
            with ExitStack() as stack:
                local_port, _, _ = stack.enter_context(server(ctx, ctx.binary(arm, "server"), mode,
                    ctx.roles["coordinator"], storage / "coordinator", folder / "coordinator-reopen"))
                peer_port, _, _ = stack.enter_context(server(ctx, ctx.binary(arm, "server"), mode,
                    ctx.roles["peer"], storage / "peer", folder / "peer-reopen"))
                client = stack.enter_context(closing(ctx.ts.connect(ctx.wire, local_port)))
                remote = stack.enter_context(closing(ctx.ts.connect(ctx.wire, peer_port)))
                for role, connection, indices in (("coordinator", client, [0, 2]), ("peer", remote, [1, 3])):
                    snapshot(ctx, connection, indices, folder / (role + "-reopen-snapshot"), expected["states"])
                ctx.ts.configure(client, local_port, peer_port)
                reply, actual = untimed_exchange(ctx, client, query, folder / "reopen-public")
                write(folder / "reopen-public.json", dict(command=query, reply=reply, restored_topology_only=True,
                      state_reseeded=False, coordinator_path=str(storage / "coordinator"), peer_path=str(storage / "peer"), mode=mode))
                require(actual == raw_oracle and reply == oracle_query["parsed"], "reopened full query differs")
            row["wal_after_reopen"] = {role: wal_receipt(storage / role, mode, budget,
                receipt_path=folder / (role + "-wal-after-reopen.json")) for role in ("coordinator", "peer")}
            require(sum(x["bytes"] for x in row["wal_after_reopen"].values()) <= budget, "combined reopened WAL exceeds frozen budget")
            require(all(row["wal_before_reopen"][r]["sha256"] == row["wal_after_reopen"][r]["sha256"] for r in ("coordinator", "peer")), "read-only TS reopen changed WAL")
        row.update(cell=cell, actual_arm=arm, mode=mode, phases=phases,
                   transport={k: v for k, v in control.items() if k != "all_raw_records"} | {"raw_result": str(folder / "transport" / "result.json")},
                   oracle={k: v for k, v in oracle_query.items() if k != "parsed"}, maximum_samples=ctx.m["maximum_samples"]["network_query_driver"],
                   valid_observation=bool(raw["minimum_samples_met"] and raw["time_target_met"] and raw["requests"] >= 1000),
                   final_state_verified=True, not_performance=False,
                   persistence_scope="same-directory ACK/reopen, full source/rollup DUMP, sample bits, public reply; not power-loss")
        shutil.rmtree(storage)
        row["storage_body"] = dict(retained=False, deliberately_deleted_after_success=True, original_path=str(storage), raw_wal_stat_and_sha_retained=True)
        write(folder / "result.json", row)
        return row
    except BaseException as error:
        write(folder / "failure.json", dict(error=repr(error), cell=cell, arm=arm, state_preserved=str(storage), finished_at=utc()))
        (folder / "failure.log").write_text(traceback.format_exc())
        raise


def run(args):
    inherited_lock()
    ctx = Context(args.output)
    folder = ctx.out / args.folder
    if args.action == "untimed":
        folder.mkdir(parents=True, exist_ok=False)
        oracle(ctx, folder / "oracle")
        controls = []
        for arm in ("baseline", "candidate"):
            for index, cell in enumerate(ctx.m["native_control"]["functional_cases"]):
                controls.append(kv_observation(ctx, cell, arm, folder / f"native-{arm}-{index}", cell["ms"], untimed=True))
        identity = {arm: ctx.binary(arm, "native-driver")["sha256"] for arm in ("baseline", "candidate")}
        write(folder / "result.json", dict(complete=True, not_performance=True, native_controls=controls,
              actual_native_elf_sha256=identity, identity_equal=len(set(identity.values())) == 1,
              interpretation="identity/function negative control only; no Native performance comparison"))
        return
    cell = ctx.m["cells_in_order"][args.cell]
    folder.mkdir(parents=True, exist_ok=False)
    rows = []
    state = dict(cell=cell, phase=args.phase, started_at=utc(), raw_rows=[], complete=False)
    write(folder / "result.json", state)
    try:
        for pair, order in enumerate(ctx.m["pair_order"]):
            for position, role in enumerate(order):
                ctx.enough_time()
                arm = ctx.m[args.phase + "_roles"][role]
                observation = folder / f"pair-{pair}-{position}-{role}"
                method = kv_observation if cell["facet"] == "idle-kv" else ts_observation
                row = method(ctx, cell, arm, observation, ctx.m[args.phase + "_ms"])
                row.update(pair=pair, role=role, position=position, phase=args.phase, actual_source=ctx.builds[arm]["source"])
                write(observation / "result.json", row)
                rows.append(row)
                state["raw_rows"].append(dict(path=str(observation / "result.json"), pair=pair, role=role,
                    position=position, actual_arm=arm, metrics=row["metrics"], valid_observation=row["valid_observation"]))
                write(folder / "result.json", state)
        state.update(complete=True, comparison=comparison(rows, cell, args.phase, ctx.m), finished_at=utc())
        write(folder / "result.json", state)
    except BaseException as error:
        state.update(error=repr(error), finished_at=utc(), comparison=comparison(rows, cell, args.phase, ctx.m))
        write(folder / "result.json", state)
        (folder / "failure.log").write_text(traceback.format_exc())
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--folder", required=True)
    parser.add_argument("--action", choices=("untimed", "cell"), required=True)
    parser.add_argument("--cell", type=int)
    parser.add_argument("--phase", choices=("aa", "ab"))
    run(parser.parse_args())
