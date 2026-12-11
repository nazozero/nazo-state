#!/usr/bin/env python3
"""Session B: TCP pop cycles, list reads, and focused semantic/reopen checks.

The server argv follows tools/redis_compat/pr158_performance/run.py. Every pop
performance cycle includes a pop and its ZADD restoration, and every reply is
checked. Latencies describe the whole pipeline batch, including client-side
reply validation; throughput counts both commands. With --wire-driver, a
standalone Rust process measures RESP2 exchanges and compares every response
byte against the known fixture. Without it, Python parses and validates each
reply. Neither mode alone establishes server saturation. The same mode and
file must drive parent and candidate. Correctness always uses Python / RESP2+3.

Examples:
  python tcp_probe.py --server /abs/server --out /abs/results.jsonl \
      --mode memory --case pop_min --cardinality 1 8 128 4096
  python tcp_probe.py --server /abs/server --out /abs/wire-results.jsonl \
      --mode memory --case pop_min --wire-driver /abs/wire-probe
  python tcp_probe.py --server /abs/server --out /abs/checks.jsonl \
      --mode sync --correctness
  python tcp_probe.py --server /abs/server --out /abs/list-results.jsonl \
      --mode memory --case list_skip_left --cardinality 8 128 \
      --large-bytes 524288 --range-count 1

List reads use one LRANGE or LINDEX per cycle. Skip fixtures replay the public RPUSH /
LPOP rotation from native_probe.rs; TCP cannot inspect the physical ring, so
physical_wrap_verified stays false and requires the corresponding Native
fixture evidence. List payloads and the existing pop workloads stay separate.
TCP LINDEX already calls visit_lrange directly, so the Native::lindex outer-Vec
removal is outside this path. A right-side single-element visit can benefit
from avoiding its temporary Vec<Cow>; lindex_front controls the untouched
left-side path. Native performance percentages cannot establish TCP gains.

Write/Sync validation kills the process only after acknowledged commands and
reopens the same native store. This establishes process-crash recovery, not
power-loss durability. Successful temporary stores are removed; failures are
retained and their paths are written to the output.
"""

import argparse
from collections import Counter
from contextlib import contextmanager
from datetime import datetime, timezone
import hashlib
import json
import math
import os
from pathlib import Path
import selectors
import shutil
import socket
import struct
import subprocess
import tempfile
import time
import traceback

from wire_measure import measure_wire


FUTURE_MS = 4_000_000_000_000
POP_CASES = ("pop_min", "pop_max", "pop_zero")
EXPIRY_CASES = ("expiry_miss_stale", "expiry_miss_plain", "expiry_hit_permanent",
                "expiry_hit_ttl", "expiry_mixed", "expiry_many")
LINDEX_CASES = ("lindex_front", "lindex_back", "lindex_middle",
                "lindex_skip_left", "lindex_skip_right")
LIST_CASES = ("list_range", "list_skip_left", "list_skip_right") + LINDEX_CASES
WRAPPED_LIST_CASES = ("list_skip_left", "list_skip_right", "lindex_skip_left", "lindex_skip_right")


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def plain(value):
    if isinstance(value, bytes):
        return {"hex": value.hex()}
    if isinstance(value, (tuple, list)):
        return [plain(item) for item in value]
    if isinstance(value, dict):
        return {str(key): plain(item) for key, item in value.items()}
    return value


def emit(path, row):
    with path.open("a", encoding="utf8") as stream:
        stream.write(json.dumps(plain(row), sort_keys=True, allow_nan=False) + "\n")
        stream.flush()


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def wire(args):
    args = [value if isinstance(value, bytes) else str(value).encode() for value in args]
    out = [b"*%d\r\n" % len(args)]
    for value in args:
        out.extend((b"$%d\r\n" % len(value), value, b"\r\n"))
    return b"".join(out)


class Connection:
    def __init__(self, port, protocol=2, observations=None, label="client"):
        self.protocol = protocol
        self.observations = observations
        self.label = label
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=30)
        self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.reader = self.sock.makefile("rb")
        if protocol == 3:
            require(self.request("HELLO", 3)[0] == "%", "HELLO 3 must return a map")

    def close(self):
        self.reader.close()
        self.sock.close()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def request(self, *args):
        args = tuple(value if isinstance(value, bytes) else str(value).encode() for value in args)
        self.sock.sendall(wire(args))
        result = self.read()
        if self.observations is not None:
            self.observations.append({"connection": self.label, "request": args,
                                      "reply": result})
        return result

    def read(self):
        line = self.reader.readline()
        require(line.endswith(b"\r\n") and len(line) >= 3, "truncated RESP line")
        tag, data = chr(line[0]), line[1:-2]
        if tag in "$!=":
            size = int(data)
            if size == -1 and tag == "$":
                return tag, None
            require(size >= 0, "invalid bulk length")
            value = self.reader.read(size)
            require(len(value) == size and self.reader.read(2) == b"\r\n", "truncated bulk")
            return tag, value
        if tag in "*~>%|":
            size = int(data)
            if size == -1 and tag == "*":
                return tag, None
            require(size >= 0, "invalid aggregate length")
            if tag in "%|":
                return tag, tuple((self.read(), self.read()) for _ in range(size))
            return tag, tuple(self.read() for _ in range(size))
        if tag == ":":
            return tag, int(data)
        if tag == "_":
            require(data == b"", "invalid RESP3 null")
            return tag, None
        require(tag in "+-,(#", "unexpected RESP marker " + repr(tag))
        return tag, data


@contextmanager
def server(binary, mode, directory, connection_limit, cores):
    command = [str(binary), "127.0.0.1:0", str(connection_limit)]
    if mode != "memory":
        command.extend((str(directory), mode))
    log_path = directory / "server.log"
    with log_path.open("ab") as log:
        child = subprocess.Popen(
            command, cwd=directory, stdout=subprocess.PIPE, stderr=log,
            preexec_fn=(lambda: os.sched_setaffinity(0, cores)) if cores else None)
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(child.stdout, selectors.EVENT_READ)
                require(bool(selector.select(60)), "server startup timed out")
            line = child.stdout.readline().decode("utf8").strip()
            require(child.poll() is None and bool(line), "server failed: " + str(log_path))
            port = int(line.rsplit(":", 1)[1])
            yield port, child.pid, command
        finally:
            if child.poll() is None:
                child.kill()
            child.wait(timeout=10)
            child.stdout.close()


def sample(pid):
    result = {"cpu_ns": time.clock_gettime_ns((~pid << 3) | 2)}
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith(("VmRSS:", "VmHWM:")):
            key = {"VmRSS": "rss_kib", "VmHWM": "peak_rss_kib"}[line.split(":")[0]]
            result[key] = int(line.split()[1])
    smaps = Path(f"/proc/{pid}/smaps_rollup")
    if smaps.exists():
        for line in smaps.read_text().splitlines():
            if line.startswith("Pss:"):
                result["pss_kib"] = int(line.split()[1])
    return result


def expect(reply, expected, context):
    if reply != expected:
        raise AssertionError(f"{context}: {reply!r} != {expected!r}")


def error(reply, prefix):
    require(reply[0] == "-" and reply[1].startswith(prefix),
            f"expected error {prefix!r}, got {reply!r}")


def numeric(reply, protocol):
    require(reply[0] == ("," if protocol == 3 else "$"), "unexpected score type")
    return float(reply[1])


def expect_rows(reply, rows, protocol, nested=None):
    if nested is None:
        nested = protocol == 3
    require(reply[0] == "*" and reply[1] is not None, "expected non-null rows")
    values = reply[1]
    if nested:
        require(len(values) == len(rows), "nested row cardinality")
        pairs = []
        for item in values:
            require(item[0] == "*" and len(item[1]) == 2, "expected member-score pair")
            pairs.append(item[1])
    else:
        require(len(values) == len(rows) * 2, "flat row cardinality")
        pairs = zip(values[::2], values[1::2])
    for pair, (member, score) in zip(pairs, rows):
        expect(pair[0], ("$", member), "member bytes")
        actual = numeric(pair[1], protocol)
        require(struct.pack("!d", actual) == struct.pack("!d", float(score)),
                f"score bits {actual!r} != {score!r}")


def expect_mpop(reply, key, rows, protocol):
    require(reply[0] == "*" and len(reply[1]) == 2, "ZMPOP outer pair")
    expect(reply[1][0], ("$", key), "ZMPOP selected key")
    expect_rows(reply[1][1], rows, protocol, nested=True)


def nil(protocol):
    return ("*", None) if protocol == 2 else ("_", None)


def bulk_nil(protocol):
    return ("$", None) if protocol == 2 else ("_", None)


def fill(connection, key, rows, metadata=True):
    reply = connection.request("DEL", key)
    require(reply[0] == ":", "DEL setup response")
    args = ["ZADD", key]
    for member, score in rows:
        args.extend((score, member))
    expect(connection.request(*args), (":", len(rows)), "initial cardinality")
    if metadata:
        expect(connection.request("PEXPIREAT", key, FUTURE_MS), (":", 1), "absolute TTL")
        expect(connection.request("BLESS", "SET", key, "NO-EVICT"), (":", 1), "protection")


def snapshot(connection, key):
    kind = connection.request("TYPE", key)
    require(kind[0] == "+", "TYPE response")
    expiry = connection.request("PEXPIRETIME", key)
    dump = connection.request("DUMP", key)
    if kind[1] == b"zset":
        content = connection.request("ZRANGE", key, 0, -1, "WITHSCORES")
    elif kind[1] == b"list":
        content = connection.request("LRANGE", key, 0, -1)
    elif kind[1] == b"string":
        content = connection.request("GET", key)
    elif kind[1] == b"none":
        content = None
    else:
        raise AssertionError("unexpected key type " + repr(kind))
    protection = connection.request("BLESS", "GET", key) if kind[1] != b"none" else None
    return {"type": kind, "content": content, "dump": dump,
            "expiry": expiry, "protection": protection}


def verify_zset(connection, key, rows, metadata):
    state = snapshot(connection, key)
    expect(state["type"], ("+", b"zset"), "stored type")
    expect_rows(state["content"], rows, connection.protocol)
    expect(state["expiry"], (":", FUTURE_MS if metadata else -1), "deadline")
    expect(state["protection"], ("*", (("$", b"NO-EVICT"),) if metadata else ()),
           "no-evict metadata")
    require(state["dump"][0] == "$" and state["dump"][1] is not None, "DUMP present")
    return state


def state_receipt(state):
    """Keep an exact state commitment after the full in-memory comparison.

    Large performance populations are verified in full above. Repeating their
    rows and DUMP hex in every timing cell adds no independent measurement.
    Focused correctness observations retain their small raw protocol replies.
    """
    content = json.dumps(plain(state["content"]), separators=(",", ":"),
                         allow_nan=False).encode()
    dump = state["dump"][1]
    return {"type": state["type"], "expiry": state["expiry"],
            "protection": state["protection"],
            "content_sha256": hashlib.sha256(content).hexdigest(),
            "dump_bytes": len(dump) if dump is not None else None,
            "dump_sha256": hashlib.sha256(dump).hexdigest() if dump is not None else None}


def expect_list(reply, values):
    expect(reply, ("*", tuple(("$", value) for value in values)), "list member bytes/order")


def verify_list(connection, key, values):
    state = snapshot(connection, key)
    expect(state["type"], ("+", b"list"), "stored list type")
    expect_list(state["content"], values)
    expect(state["expiry"], (":", FUTURE_MS), "list deadline")
    expect(state["protection"], ("*", (("$", b"NO-EVICT"),)), "list no-evict metadata")
    require(state["dump"][0] == "$" and state["dump"][1] is not None, "list DUMP present")
    return state


def list_member(index):
    # Match native_probe.rs::members(count, b'l') byte for byte. Pop's member()
    # remains unchanged so existing pop measurements keep the same input data.
    return index.to_bytes(8, "big") + (index ^ ((1 << 64) - 1)).to_bytes(8, "big") + b"l" * 16


def list_setup(connection, key, args, directory, cardinality):
    """Replay the Native probe's public-operation recipe; inspect no raw bytes."""
    wal = directory / "state.wal"
    budget = args.max_wal_mib * 1024 * 1024

    def mutate(*command):
        reply = connection.request(*command)
        if args.mode != "memory" and wal.exists():
            require(wal.stat().st_size <= budget, "list fixture exceeded selected WAL budget")
        return reply

    expect(mutate("DEL", key), (":", 0), "fresh list fixture")
    if args.case not in WRAPPED_LIST_CASES:
        values = [list_member(i) for i in range(cardinality)]
        expect(mutate("RPUSH", key, *values), (":", cardinality), "initial list RPUSH")
    else:
        require(cardinality >= 8, "skip-list fixture requires cardinality >= 8")
        large = b"X" * args.large_bytes
        spacer = b"Y" * (args.large_bytes + 1)
        small = [list_member(i) for i in range(cardinality - 1)]
        expect(mutate("RPUSH", key, large, spacer, *small), (":", cardinality + 1),
               "initial RPUSH A B small")
        expect(mutate("LPOP", key), ("$", large), "initial LPOP A")
        expect(mutate("RPUSH", key, large), (":", cardinality + 1), "wrapping RPUSH A")
        expect(mutate("LPOP", key), ("$", spacer), "initial LPOP B")
        if args.case in ("list_skip_left", "lindex_skip_left"):
            for value in small:
                expect(mutate("LPOP", key), ("$", value), "rotating small LPOP")
                expect(mutate("RPUSH", key, value), (":", cardinality), "rotating small RPUSH")
            values = [large, *small]
        else:
            values = [*small, large]
    expect_list(connection.request("LRANGE", key, 0, -1), values)
    expect(mutate("PEXPIREAT", key, FUTURE_MS), (":", 1), "list absolute TTL")
    expect(mutate("BLESS", "SET", key, "NO-EVICT"), (":", 1), "list protection")
    return values, wal.stat().st_size if wal.exists() else None


def percentile(histogram, fraction):
    rank = max(1, math.ceil(sum(histogram.values()) * fraction))
    for value, count in sorted(histogram.items()):
        rank -= count
        if rank <= 0:
            return value / 1000
    raise AssertionError("empty histogram")


def member(index):
    # Exactly 32 bytes, unique at all tested cardinalities, with embedded NUL
    # and non-UTF8 bytes. The leading big-endian index fixes binary tie order.
    return index.to_bytes(8, "big") + bytes((0, 255, 128, 13, 10, 32, 127, 1)) * 3


def pop_response_resp2(rows, added):
    """Encode the known integer-score fixture, never a sampled server reply."""
    flat = []
    for value, score in rows:
        # The performance fixture uses exact nonnegative integer scores; their
        # RESP2 score bulk strings have no decimal point or exponent.
        require(type(score) is int and 0 <= score < (1 << 53),
                "wire pop fixture requires exactly representable integer scores")
        flat.extend((value, str(score).encode("ascii")))
    return wire(flat) + b":%d\r\n" % added


def measure_python(args, port, pipeline, check_cycle, pid, *, commands_per_batch, max_batches):
    """Measure only Python's cyclic exchange loop, with the same fixture / cap."""
    histogram = Counter()
    with Connection(port, args.protocol) as connection:
        def batch():
            connection.sock.sendall(pipeline)
            for _ in range(args.batch_cycles):
                check_cycle(connection)

        warmup_started = time.monotonic_ns()
        for _ in range(args.warmup_batches):
            batch()
        warmup_ns = time.monotonic_ns() - warmup_started
        before = sample(pid)
        driver_before = time.process_time_ns()
        started = time.monotonic_ns()
        batches = 0
        while batches < max_batches:
            start = time.monotonic_ns()
            batch()
            histogram[time.monotonic_ns() - start] += 1
            batches += 1
            if (time.monotonic_ns() - started) / 1e9 >= args.duration:
                break
        elapsed_ns = time.monotonic_ns() - started
        driver_cpu = time.process_time_ns() - driver_before
        after = sample(pid)
    commands = batches * commands_per_batch
    seconds = elapsed_ns / 1e9
    duration_met = seconds >= args.duration
    server_cpu = after["cpu_ns"] - before["cpu_ns"]
    return {"commands": commands, "batches": batches, "sample_count": batches,
            "commands_per_batch": commands_per_batch, "warmup_batches": args.warmup_batches,
            "warmup_ns": warmup_ns, "seconds": seconds, "elapsed_ns": elapsed_ns,
            "commands_per_second": commands / seconds,
            "cycles_per_second": batches * args.batch_cycles / seconds,
            "batch_p50_us": percentile(histogram, .50),
            "batch_p99_us": percentile(histogram, .99),
            "latency_bound": "observed_nanoseconds", "nearest_rank_percentiles": True,
            "batch_min_ns": min(histogram), "batch_max_ns": max(histogram),
            "server_cpu_ns_per_command": server_cpu / commands, "server_cpu_ns": server_cpu,
            "driver_cpu_ns_per_command": driver_cpu / commands, "client_cpu_ns": driver_cpu,
            "server_memory": {key: value for key, value in after.items() if key != "cpu_ns"},
            "server_memory_before": {key: value for key, value in before.items() if key != "cpu_ns"},
            "duration_target_met": duration_met, "batch_cap": max_batches,
            "batch_cap_reached": batches == max_batches,
            "stop_reason": "duration" if duration_met else "batch_cap",
            "p99_resolution_limited": batches < 100, "minimum_batches_enforced": False,
            "response_checks": commands, "histogram_ns": sorted(histogram.items()),
            "histogram_is_upper_bounds": False, "all_response_bytes_verified": False,
            "request_bytes_per_batch": len(pipeline),
            "driver": "Python socket/RESP parser with semantic response comparison",
            "driver_cpu_scope": "Python measured exchange loop",
            "server_cpu_scope": "before/after Python measured loop including boundary overhead"}


def measure_performance(args, port, pipeline, response, check_cycle, pid, directory, *,
                        commands_per_cycle, max_batches):
    """Called after fixture setup has closed its Python connection."""
    commands_per_batch = args.batch_cycles * commands_per_cycle
    if args.wire_driver is not None:
        metrics = measure_wire(args.wire_driver, port, pipeline, response, args, sample,
                               pid, directory, commands_per_batch=commands_per_batch,
                               max_batches=max_batches)
        # Preserve the receipt even after a successful outer run removes its
        # temporary store. The histogram already lives in metrics, so the
        # summary references that field instead of repeating all its bins.
        receipt = json.loads(Path(metrics["wire_receipt"]).read_text(encoding="utf8"))
        summary = {key: value for key, value in receipt.items() if key != "metrics"}
        summary["finished"] = {key: value for key, value in receipt["finished"].items()
                               if key != "histogram_upper_ns"}
        summary["histogram_result_field"] = "histogram_ns"
        summary["artifact_policy"] = "remove after all checks pass and result is written; retain on failure"
        metrics["wire_receipt_summary"] = summary
        metrics["expected_response_source"] = "known fixture rows / selected list values; never sampled replies"
    else:
        metrics = measure_python(args, port, pipeline, check_cycle, pid,
                                 commands_per_batch=commands_per_batch, max_batches=max_batches)
    # If final-state or reopen verification fails, retain the measurements in
    # the failure row as well as the on-disk wire receipt and diagnostics.
    args._measurement = metrics
    return metrics


def performance(args, directory, cardinality):
    rows = [(member(i), i) for i in range(cardinality)]
    key = b"session-b:pop:performance"
    chosen = rows[-1] if args.case == "pop_max" else rows[0]
    pop_command = "ZPOPMAX" if args.case == "pop_max" else "ZPOPMIN"
    pop_count = 0 if args.case == "pop_zero" else 1
    cycle = wire((pop_command, key, pop_count)) + wire(("ZADD", key, chosen[1], chosen[0]))
    pipeline = cycle * args.batch_cycles
    expected_pop = [] if pop_count == 0 else [chosen]
    expected_add = (":", int(pop_count != 0))
    response = pop_response_resp2(expected_pop, expected_add[1]) * args.batch_cycles

    def check_cycle(connection):
        expect_rows(connection.read(), expected_pop, args.protocol)
        expect(connection.read(), expected_add, "cycle ZADD restoration")

    # Conservatively bound ordinary full-value native WAL for both commands,
    # including setup and warmup. This is a safety cap, never extra workload.
    value_bound = 6 + cardinality * 44 + 512
    wal_setup_bound = 4 * value_bound
    wal_cycle_bound = 2 * value_bound if pop_count else 0
    batch_bound = wal_cycle_bound * args.batch_cycles
    budget = args.max_wal_mib * 1024 * 1024
    cap = args.max_batches
    if args.mode != "memory":
        require(budget > wal_setup_bound, "WAL budget cannot cover setup")
        if batch_bound:
            cap = min(cap, (budget - wal_setup_bound) // batch_bound - args.warmup_batches)
        require(cap > 0, "WAL budget cannot cover setup, warmup, and one batch")
        require(shutil.disk_usage(directory).free > budget + 64 * 1024 * 1024,
                "insufficient free space for selected WAL cap")
    with server(args.server, args.mode, directory, args.connection_limit, args.server_cpus) as (port, pid, command):
        with Connection(port, args.protocol) as connection:
            fill(connection, key, rows)
        # No setup connection remains open while the selected driver connects;
        # this also supports a server connection admission limit of one.
        metrics = measure_performance(args, port, pipeline, response, check_cycle, pid,
                                      directory, commands_per_cycle=2, max_batches=cap)
        with Connection(port, args.protocol) as connection:
            # A one-member pop deletes the key. Recreating it with ZADD must
            # clear TTL/protection. Larger sets and count-zero retain metadata.
            metadata = cardinality != 1 or pop_count == 0
            final = verify_zset(connection, key, rows, metadata)
    recovered = None
    if args.mode != "memory":
        require((directory / "state.wal").is_file(), "ordinary native WAL expected")
        with server(args.server, args.mode, directory, args.connection_limit, args.server_cpus) as (port, _, _):
            with Connection(port, args.protocol) as connection:
                recovered = verify_zset(connection, key, rows, metadata)
                expect(recovered, final, "ACK then SIGKILL/reopen state")
    return {"kind": "performance", "case": args.case, "mode": args.mode,
            "protocol": args.protocol, "cardinality": cardinality, "member_bytes": 32,
            "server_argv": command, "batch_cycles": args.batch_cycles,
            "commands_per_cycle": 2, **metrics,
            "wal_bound_per_batch": batch_bound if args.mode != "memory" else None,
            "wal_setup_bound": wal_setup_bound if args.mode != "memory" else None,
            "final_state_verified": True,
            "reopen_verified": recovered is not None,
            "reopen_kind": "SIGKILL after ACK then native reopen" if recovered is not None else None,
            "metadata_expected_retained": metadata,
            "final_state": state_receipt(final),
            "native_raw_bytes_verified": False,
            "state_verification": "all sorted rows/scores, DUMP, absolute TTL, no-evict"}


def performance_list(args, directory, cardinality):
    is_index = args.case in LINDEX_CASES
    selected_count = 1 if is_index else args.range_count
    require(1 <= selected_count <= cardinality, "list range must select 1..cardinality members")
    wrapped_recipe = args.case in WRAPPED_LIST_CASES
    if wrapped_recipe:
        require(cardinality >= 8 and selected_count <= cardinality - 3,
                "skip range must force traversal from the excluded large element")
    if args.case in ("list_skip_left", "lindex_skip_left"):
        first, last = 1, selected_count
    elif args.case in ("list_skip_right", "lindex_skip_right"):
        first, last = cardinality - selected_count - 1, cardinality - 2
    elif args.case == "lindex_front":
        first = last = 0
    elif args.case == "lindex_back":
        first = last = cardinality - 1
    elif args.case == "lindex_middle":
        first = last = cardinality // 2
    else:
        first = (cardinality - selected_count) // 2
        last = first + selected_count - 1
    if args.mode != "memory":
        require(shutil.disk_usage(directory).free > args.max_wal_mib * 1024 * 1024 + 64 * 1024 * 1024,
                "insufficient free space for list fixture WAL budget")
    key = b"session-b:list:performance"
    read_command = ("LINDEX", key, first) if is_index else ("LRANGE", key, first, last)
    pipeline = wire(read_command) * args.batch_cycles
    with server(args.server, args.mode, directory, args.connection_limit, args.server_cpus) as (port, pid, command):
        with Connection(port, args.protocol) as connection:
            values, setup_wal_bytes = list_setup(connection, key, args, directory, cardinality)
            selected = values[first:last + 1]
            require(len(selected) == selected_count and all(len(value) == 32 for value in selected),
                    "measured range must include exactly the selected ordinary members")
            if is_index:
                expected_reply = ("$", selected[0])
                response = b"$%d\r\n" % len(selected[0]) + selected[0] + b"\r\n"
            else:
                expected_reply = ("*", tuple(("$", value) for value in selected))
                response = wire(selected)
            # Both RESP2 forms come only from known fixture members; no
            # observed response seeds the exact wire oracle.
            response *= args.batch_cycles

        def check_cycle(connection):
            expect(connection.read(), expected_reply, read_command[0] + " complete reply")

        metrics = measure_performance(args, port, pipeline, response, check_cycle, pid,
                                      directory, commands_per_cycle=1,
                                      max_batches=args.max_batches)
        with Connection(port, args.protocol) as connection:
            final = verify_list(connection, key, values)
    recovered = None
    if args.mode != "memory":
        require((directory / "state.wal").is_file(), "ordinary native WAL expected")
        with server(args.server, args.mode, directory, args.connection_limit, args.server_cpus) as (port, _, _):
            with Connection(port, args.protocol) as connection:
                recovered = verify_list(connection, key, values)
                expect(recovered, final, "list ACK then SIGKILL/reopen state")
    return {"kind": "performance", "case": args.case, "mode": args.mode,
            "protocol": args.protocol, "cardinality": cardinality, "member_bytes": 32,
            "large_bytes": args.large_bytes if wrapped_recipe else None,
            "range_count": selected_count, "selected_first": first, "selected_last": last,
            "read_command": read_command[0], "index": first if is_index else None,
            "visit_direction": "left" if first <= cardinality - last - 1 else "right",
            "tcp_list_path": "server calls visit_lrange directly; Native::lindex outer-Vec removal is not exercised",
            "single_read_control": args.case == "lindex_front",
            "server_argv": command, "batch_cycles": args.batch_cycles,
            "commands_per_cycle": 1, **metrics, "wal_setup_bytes": setup_wal_bytes,
            "wal_bound_per_batch": 0 if args.mode != "memory" else None,
            "final_state_verified": True,
            "reopen_verified": recovered is not None,
            "reopen_kind": "SIGKILL after ACK then native reopen" if recovered is not None else None,
            "metadata_expected_retained": True, "final_state": state_receipt(final),
            "native_raw_bytes_verified": False,
            "physical_wrap_verified": False, "wrapped_fixture_requested": wrapped_recipe,
            "fixture_recipe": ("native_probe.rs::prepare_wrapped_list" if wrapped_recipe
                               else "native_probe.rs::members + RPUSH"),
            "physical_layout_evidence": "TCP checks public contents only; pair with the same-trace Native probe",
            "state_verification": "all list members in order, DUMP, absolute TTL, no-evict"}


def expiry_keys(cardinality, prefix=b"expiry:long-key:namespace:"):
    # The frozen native SHORT_KEY limit is 16. This namespace deliberately
    # exercises the long bank, whose future hint is not retired by the
    # short-bank idle-deadline-arena reclamation.
    require(len(prefix) > 16, "TCP expiry namespace must use the long-key bank")
    return tuple([prefix + tag + b":" + f"{index:04d}".encode()
                  for index in range(cardinality)] for tag in (b"p", b"t", b"m"))


def expiry_setup(connection, cardinality, dated, stale,
                 prefix=b"expiry:long-key:namespace:"):
    permanent, live, missing = expiry_keys(cardinality, prefix)
    value = b"e" * 32
    for key in permanent:
        expect(connection.request("SET", key, value), ("+", b"OK"), "permanent string setup")
        expect(connection.request("BLESS", "SET", key, "NO-EVICT"), (":", 1), "permanent metadata")
    if dated:
        for key in live:
            expect(connection.request("SET", key, value, "PXAT", FUTURE_MS), ("+", b"OK"), "live TTL setup")
            expect(connection.request("BLESS", "SET", key, "NO-EVICT"), (":", 1), "TTL metadata")
    if stale:
        # No shard-count option exists on the frozen service CLI. Seed the
        # target key's own future deadline summary, then remove the value
        # through the public DEL command. The long bank has no idle-arena
        # hint reset; no timed command or fixture uses FLUSH. This is a source
        # invariant, not a claimed direct observation of internal hint bits.
        for key in missing:
            expect(connection.request("SET", key, value, "PXAT", FUTURE_MS), ("+", b"OK"), "stale hint setup")
            expect(connection.request("DEL", key), (":", 1), "stale hint delete")
    return permanent, live, missing


def expiry_verify(connection, cardinality, dated,
                  prefix=b"expiry:long-key:namespace:", check_dbsize=True):
    permanent, live, missing = expiry_keys(cardinality, prefix)
    result = {}
    for keys, present, deadline in (
            (permanent, True, -1), (live, dated, FUTURE_MS), (missing, False, -2)):
        for key in keys:
            state = snapshot(connection, key)
            if present:
                expect(state["type"], ("+", b"string"), "TTL fixture type")
                expect(state["content"], ("$", b"e" * 32), "TTL fixture entire value")
                expect(state["expiry"], (":", deadline), "TTL fixture absolute deadline")
                expect(state["protection"], ("*", (("$", b"NO-EVICT"),)), "TTL fixture no-evict")
                require(state["dump"][0] == "$" and state["dump"][1] is not None, "TTL fixture DUMP")
            else:
                expect(state["type"], ("+", b"none"), "missing remains missing")
                expect(state["expiry"], (":", -2), "missing deadline")
                expect(state["dump"], bulk_nil(connection.protocol), "missing DUMP")
            result[key] = state
    if check_dbsize:
        expect(connection.request("DBSIZE"), (":", cardinality * (2 if dated else 1)),
               "complete fixture key count")
    return result


def performance_expiry(args, directory, cardinality):
    require(cardinality == 8, "TCP TTL study uses the declared small fixture")
    dated = args.case != "expiry_miss_plain"
    stale = args.case in ("expiry_miss_stale", "expiry_mixed", "expiry_many")
    permanent, live, missing = expiry_keys(cardinality)
    value_reply = ("$", b"e" * 32)
    value_wire = b"$32\r\n" + b"e" * 32 + b"\r\n"
    nil_reply = bulk_nil(args.protocol)
    nil_wire = b"$-1\r\n" if args.protocol == 2 else b"_\r\n"
    commands_per_cycle = 2 if args.case == "expiry_mixed" else 1
    command_sequences = []
    for cycle in range(args.batch_cycles):
        index = cycle % cardinality
        if args.case in ("expiry_miss_stale", "expiry_miss_plain"):
            commands = [("GET", missing[index])]
            expected, cycle_response = [nil_reply], nil_wire
        elif args.case == "expiry_hit_permanent":
            commands = [("GET", permanent[index])]
            expected, cycle_response = [value_reply], value_wire
        elif args.case == "expiry_hit_ttl":
            commands = [("GET", live[index])]
            expected, cycle_response = [value_reply], value_wire
        elif args.case == "expiry_mixed":
            commands = [("GET", live[index]), ("GET", missing[index])]
            expected, cycle_response = [value_reply, nil_reply], value_wire + nil_wire
        else:
            commands = [("MGET", live[index], missing[index])]
            expected = [("*", (value_reply, nil_reply))]
            cycle_response = b"*2\r\n" + value_wire + nil_wire
        command_sequences.extend(wire(command) for command in commands)
    pipeline = b"".join(command_sequences)
    response = cycle_response * args.batch_cycles

    def check_cycle(connection):
        for wanted in expected:
            expect(connection.read(), wanted, "TTL GET/MGET complete response")

    with server(args.server, args.mode, directory, args.connection_limit, args.server_cpus) as (port, pid, command):
        with Connection(port, args.protocol) as connection:
            expiry_setup(connection, cardinality, dated, stale)
            before = expiry_verify(connection, cardinality, dated)
        setup_wal_bytes = (directory / "state.wal").stat().st_size if (directory / "state.wal").exists() else 0
        require(setup_wal_bytes <= args.max_wal_mib * 1024 * 1024, "TTL fixture exceeded declared WAL budget")
        metrics = measure_performance(args, port, pipeline, response, check_cycle, pid,
                                      directory, commands_per_cycle=commands_per_cycle,
                                      max_batches=args.max_batches)
        with Connection(port, args.protocol) as connection:
            final = expiry_verify(connection, cardinality, dated)
            expect(final, before, "read-only TTL fixture unchanged")
    recovered = None
    if args.mode != "memory":
        require((directory / "state.wal").is_file(), "ordinary native WAL expected")
        with server(args.server, args.mode, directory, args.connection_limit, args.server_cpus) as (port, _, _):
            with Connection(port, args.protocol) as connection:
                recovered = expiry_verify(connection, cardinality, dated)
                expect(recovered, final, "TTL fixture ACK then SIGKILL/reopen")
    return {"kind": "performance", "case": args.case, "mode": args.mode,
            "protocol": args.protocol, "cardinality": cardinality, "member_bytes": 32,
            "ttl_read_fixture": True, "timed_writes": 0,
            "hint_coverage_verified": False, "target_hint_seeded_by_own_key": stale,
            "native_target_shards": None,
            "service_shards": "unmodified default: 8 if available_parallelism is one; otherwise 256",
            "affinity_contract": "one allowed CPU; shard count is inferred from frozen source, not directly observed",
            "server_argv": command, "batch_cycles": args.batch_cycles,
            "commands_per_cycle": commands_per_cycle, **metrics,
            "wal_setup_bytes": setup_wal_bytes, "wal_bound_per_batch": 0,
            "final_state_verified": True, "reopen_verified": recovered is not None,
            "reopen_kind": "SIGKILL after ACK then native reopen" if recovered is not None else None,
            "metadata_expected_retained": True,
            "final_state": {key.hex(): state_receipt(state) for key, state in final.items()},
            "state_verification": "all fixture keys, exact GET/DUMP, absolute TTL, NO-EVICT, missing rows and DBSIZE"}


def correctness_expiry_protocol(port, protocol, observations):
    prefix = f"expiry:correctness:{protocol}:".encode()
    with Connection(port, protocol, observations, f"expiry-{protocol}") as connection:
        permanent, live, missing = expiry_setup(connection, 2, True, True, prefix)
        for _ in range(3):
            expect(connection.request("GET", missing[0]), bulk_nil(protocol), "repeat TTL-miss")
            expect(connection.request("MGET", live[0], missing[0], permanent[0]),
                   ("*", (("$", b"e" * 32), bulk_nil(protocol), ("$", b"e" * 32))),
                   "live-TTL then missing then permanent snapshot")
        return expiry_verify(connection, 2, True, prefix, check_dbsize=False)


def correctness_protocol(port, protocol, observations):
    prefix = f"session-b:correct:{protocol}:".encode()
    key, missing, wrong, moved, watched = [prefix + name for name in
                                          (b"pop", b"missing", b"wrong", b"mpop", b"watch")]
    keys = (key, missing, wrong, moved, watched)
    rows = [(b"", float("-inf")), (b"\x00\xff", 0.), (b"a", 0.),
            (b"b", 2.), (b"\xff\x00", float("inf"))]
    with Connection(port, protocol, observations, f"writer-{protocol}") as connection:
        for verb in ("ZPOPMIN", "ZPOPMAX"):
            for count in (None, 0, 2):
                command = (verb, missing) if count is None else (verb, missing, count)
                expect_rows(connection.request(*command), [], protocol,
                            nested=protocol == 3 and count is not None)
        expect(connection.request("ZMPOP", 1, missing, "MIN"), nil(protocol), "missing ZMPOP")
        error(connection.request("ZMPOP", 1, missing, "MIN", "COUNT", 0),
              b"ERR count should be greater than 0")
        fill(connection, key, rows)
        # Explicit -0 input is normalized by ZADD, while both tie members remain.
        expect(connection.request("ZADD", key, "-0", rows[1][0]), (":", 0), "negative zero")
        before = verify_zset(connection, key, rows, True)
        for verb in ("ZPOPMIN", "ZPOPMAX"):
            expect_rows(connection.request(verb, key, 0), [], protocol)
            expect(snapshot(connection, key), before, "count zero preserves full state")
        expect_rows(connection.request("ZPOPMIN", key), rows[:1], protocol, nested=False)
        verify_zset(connection, key, rows[1:], True)
        expect_rows(connection.request("ZPOPMAX", key, 2), list(reversed(rows[-2:])), protocol)
        verify_zset(connection, key, rows[1:3], True)
        expect_rows(connection.request("ZPOPMIN", key, 99), rows[1:3], protocol)
        expect(connection.request("TYPE", key), ("+", b"none"), "all-pop deletes key")
        expect(connection.request("PEXPIRETIME", key), (":", -2), "deleted key expiry")

        expect(connection.request("SET", wrong, b"not-a-zset\x00\xff"), ("+", b"OK"), "wrong type setup")
        wrong_before = snapshot(connection, wrong)
        for verb in ("ZPOPMIN", "ZPOPMAX"):
            for count in (0, 1):
                error(connection.request(verb, wrong, count), b"WRONGTYPE")
        error(connection.request("ZMPOP", 1, wrong, "MAX"), b"WRONGTYPE")
        error(connection.request("ZMPOP", 1, wrong, "MIN", "COUNT", 0),
              b"ERR count should be greater than 0")
        expect(snapshot(connection, wrong), wrong_before, "errors preserve wrong-type state")

        fill(connection, moved, rows)
        expect_mpop(connection.request("ZMPOP", 3, missing, moved, wrong, "MAX", "COUNT", 2),
                    moved, list(reversed(rows[-2:])), protocol)
        verify_zset(connection, moved, rows[:-2], True)
        expect_mpop(connection.request("ZMPOP", 2, missing, moved, "MIN", "COUNT", 1),
                    moved, rows[:1], protocol)
        verify_zset(connection, moved, rows[1:-2], True)
        expect_mpop(connection.request("ZMPOP", 1, moved, "MAX", "COUNT", 99),
                    moved, list(reversed(rows[1:-2])), protocol)
        expect(connection.request("TYPE", moved), ("+", b"none"), "ZMPOP all-ties deletes key")

        watch_rows = [(b"one", 1), (b"two", 2), (b"three", 3)]
        fill(connection, watched, watch_rows)
        with Connection(port, protocol, observations, f"watcher-{protocol}") as watcher:
            expect(watcher.request("WATCH", watched), ("+", b"OK"), "WATCH setup")
            expect_rows(connection.request("ZPOPMIN", watched, 0), [], protocol)
            expect(watcher.request("MULTI"), ("+", b"OK"), "MULTI")
            expect(watcher.request("ZCARD", watched), ("+", b"QUEUED"), "queued ZCARD")
            expect(watcher.request("EXEC"), ("*", ((":", 3),)), "no-op does not invalidate WATCH")

            expect(watcher.request("WATCH", watched), ("+", b"OK"), "WATCH mutation")
            expect_rows(connection.request("ZPOPMAX", watched, 1), watch_rows[-1:], protocol)
            expect(connection.request("ZADD", watched, 3, b"three"), (":", 1), "restore watched member")
            expect(watcher.request("MULTI"), ("+", b"OK"), "MULTI after mutation")
            expect(watcher.request("ZCARD", watched), ("+", b"QUEUED"), "queued changed ZCARD")
            expect(watcher.request("EXEC"), nil(protocol), "real mutation invalidates WATCH")

            expect(watcher.request("WATCH", wrong), ("+", b"OK"), "WATCH wrong type")
            error(connection.request("ZPOPMIN", wrong, 0), b"WRONGTYPE")
            expect(watcher.request("MULTI"), ("+", b"OK"), "MULTI error")
            expect(watcher.request("GET", wrong), ("+", b"QUEUED"), "queued GET")
            expect(watcher.request("EXEC"), ("*", (("$", b"not-a-zset\x00\xff"),)),
                   "failed pop does not invalidate WATCH")

        expect(connection.request("MULTI"), ("+", b"OK"), "transaction setup")
        expect(connection.request("ZPOPMIN", watched, 1), ("+", b"QUEUED"), "queued pop")
        expect(connection.request("ZADD", watched, 1, b"one"), ("+", b"QUEUED"), "queued restoration")
        transaction = connection.request("EXEC")
        require(transaction[0] == "*" and len(transaction[1]) == 2, "transaction result count")
        expect_rows(transaction[1][0], watch_rows[:1], protocol)
        expect(transaction[1][1], (":", 1), "transaction restoration result")
        verify_zset(connection, watched, watch_rows, True)
        # Leave a partially popped, protected live key for durable recovery.
        fill(connection, key, rows)
        expect_rows(connection.request("ZPOPMAX", key, 1), rows[-1:], protocol)
        verify_zset(connection, key, rows[:-1], True)
        return {item: snapshot(connection, item) for item in keys}


def correctness_list_protocol(port, protocol, observations):
    prefix = f"session-b:list-correct:{protocol}:".encode()
    left, right, deleted, missing, wrong = [prefix + name for name in
                                          (b"left", b"right", b"deleted", b"missing", b"wrong")]
    values = [list_member(i) for i in range(8)]
    missing_item = ("$", None) if protocol == 2 else ("_", None)
    with Connection(port, protocol, observations, f"list-writer-{protocol}") as connection:
        expect_list(connection.request("LRANGE", missing, 0, -1), [])
        expect(connection.request("LINDEX", missing, 0), missing_item, "missing LINDEX")
        expect(connection.request("LTRIM", missing, 0, -1), ("+", b"OK"), "missing LTRIM")

        def setup(key, items):
            expect(connection.request("RPUSH", key, *items), (":", len(items)), "list correctness RPUSH")
            expect(connection.request("PEXPIREAT", key, FUTURE_MS), (":", 1), "list correctness TTL")
            expect(connection.request("BLESS", "SET", key, "NO-EVICT"), (":", 1),
                   "list correctness no-evict")

        for key, first, last, retained in ((left, 2, -1, values[2:]),
                                           (right, 0, -3, values[:-2])):
            setup(key, values)
            for start, stop, expected in ((0, -1, values), (0, 0, values[:1]),
                                          (-1, -1, values[-1:]), (2, 4, values[2:5]),
                                          (-3, -1, values[-3:]), (8, 99, []), (4, 2, []),
                                          (-(1 << 63), (1 << 63) - 1, values)):
                expect_list(connection.request("LRANGE", key, start, stop), expected)
            for index, expected in ((0, values[0]), (3, values[3]), (7, values[7]),
                                    (-1, values[-1]), (-3, values[-3]), (-8, values[0]),
                                    (8, None), (99, None), (-9, None),
                                    (-(1 << 63), None), ((1 << 63) - 1, None)):
                expect(connection.request("LINDEX", key, index),
                       missing_item if expected is None else ("$", expected),
                       "LINDEX ordinary / negative / out-of-range index")
            verify_list(connection, key, values)
            with Connection(port, protocol, observations, f"list-watcher-{protocol}") as watcher:
                expect(watcher.request("WATCH", key), ("+", b"OK"), "WATCH before list read")
                expect_list(connection.request("LRANGE", key, 1, 2), values[1:3])
                expect_list(connection.request("LRANGE", key, 4, 2), [])
                expect(connection.request("LINDEX", key, -1), ("$", values[-1]), "watched LINDEX")
                expect(watcher.request("MULTI"), ("+", b"OK"), "list read MULTI")
                expect(watcher.request("LLEN", key), ("+", b"QUEUED"), "list read queued LLEN")
                expect(watcher.request("EXEC"), ("*", ((":", 8),)), "LRANGE preserves WATCH")

                expect(watcher.request("WATCH", key), ("+", b"OK"), "WATCH before LTRIM")
                expect(connection.request("LTRIM", key, first, last), ("+", b"OK"), "directional LTRIM")
                expect(watcher.request("MULTI"), ("+", b"OK"), "list trim MULTI")
                expect(watcher.request("LLEN", key), ("+", b"QUEUED"), "list trim queued LLEN")
                expect(watcher.request("EXEC"), nil(protocol), "actual LTRIM invalidates WATCH")
            verify_list(connection, key, retained)
            expect(connection.request("LTRIM", key, -4, -2), ("+", b"OK"), "trim both boundaries")
            verify_list(connection, key, retained[-4:-1])

        setup(deleted, values[:3])
        expect(connection.request("LTRIM", deleted, 3, 2), ("+", b"OK"), "empty range deletes list")
        expect(connection.request("TYPE", deleted), ("+", b"none"), "trimmed-empty type")
        expect(connection.request("PEXPIRETIME", deleted), (":", -2), "trimmed-empty TTL")
        expect(connection.request("SET", wrong, b"list-wrong\x00\xff"), ("+", b"OK"), "list wrongtype setup")
        before = snapshot(connection, wrong)
        error(connection.request("LRANGE", wrong, 0, -1), b"WRONGTYPE")
        error(connection.request("LINDEX", wrong, 0), b"WRONGTYPE")
        error(connection.request("LTRIM", wrong, 0, -1), b"WRONGTYPE")
        expect(snapshot(connection, wrong), before, "list errors preserve state")
        return {key: snapshot(connection, key) for key in (left, right, deleted, missing, wrong)}


def correctness(args, directory):
    observations = []
    args._observations = observations
    expected = {}
    with server(args.server, args.mode, directory, args.connection_limit, args.server_cpus) as (port, _, command):
        for protocol in (2, 3):
            expected[protocol] = correctness_protocol(port, protocol, observations)
            expected[protocol].update(correctness_list_protocol(port, protocol, observations))
            expected[protocol].update(correctness_expiry_protocol(port, protocol, observations))
    reopened = False
    if args.mode != "memory":
        require((directory / "state.wal").is_file(), "ordinary native WAL expected")
        with server(args.server, args.mode, directory, args.connection_limit, args.server_cpus) as (port, _, _):
            for protocol, states in expected.items():
                with Connection(port, protocol, observations, f"reopen-{protocol}") as connection:
                    for key, state in states.items():
                        expect(snapshot(connection, key), state, "correctness ACK/reopen " + repr(key))
        reopened = True
    return {"kind": "correctness", "mode": args.mode, "protocols": [2, 3],
            "coverage": ["sorted-set pop/ZMPOP", "list LRANGE/LINDEX/LTRIM", "WATCH", "metadata/reopen", "GET/MGET live TTL and missing"],
            "server_argv": command, "observations": observations,
            "requests_observed": len(observations), "final_state_verified": True,
            "reopen_verified": reopened,
            "reopen_kind": "SIGKILL after ACK then native reopen" if reopened else None,
            "states": {str(protocol): {key.hex(): state for key, state in states.items()}
                       for protocol, states in expected.items()},
            "native_raw_bytes_verified": False}


def cpus(raw):
    result = set()
    for item in raw.split(","):
        ends = [int(value) for value in item.split("-")]
        require(len(ends) in (1, 2), "invalid CPU range")
        result.update(range(ends[0], ends[-1] + 1))
    require(bool(result) and result <= os.sched_getaffinity(0), "unavailable CPU affinity")
    return sorted(result)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--server", required=True, type=Path)
    parser.add_argument("--wire-driver", type=Path,
                        help="standalone Rust wire-probe binary; RESP2 performance only, ignored by correctness")
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--mode", required=True, choices=("memory", "write", "sync"))
    parser.add_argument("--case", choices=POP_CASES + LIST_CASES + EXPIRY_CASES, default="pop_min")
    parser.add_argument("--cardinality", nargs="+", type=int, choices=(1, 8, 128, 4096),
                        default=[1, 8, 128, 4096])
    parser.add_argument("--duration", type=float, default=.5)
    parser.add_argument("--large-bytes", type=int, default=32768)
    parser.add_argument("--range-count", type=int, default=1)
    parser.add_argument("--protocol", type=int, choices=(2, 3), default=2)
    parser.add_argument("--correctness", action="store_true")
    parser.add_argument("--storage", type=Path)
    parser.add_argument("--connection-limit", "--threads", dest="connection_limit", type=int, default=64,
                        help="server connection admission limit (legacy --threads alias; not a thread count)")
    parser.add_argument("--server-cpus", type=cpus)
    parser.add_argument("--client-cpus", type=cpus)
    parser.add_argument("--batch-cycles", type=int, default=32)
    parser.add_argument("--warmup-batches", type=int, default=2)
    parser.add_argument("--max-batches", type=int, default=100000)
    parser.add_argument("--max-wal-mib", type=int, default=256)
    args = parser.parse_args()
    require(math.isfinite(args.duration) and args.duration > 0 and
            args.connection_limit > 0 and args.batch_cycles > 0 and
            args.max_batches > 0 and args.max_wal_mib > 0 and args.warmup_batches >= 0,
            "durations and bounds must be positive; warmup may be zero")
    require(not args.correctness or args.connection_limit >= 2,
            "WATCH correctness requires at least two concurrent connections")
    use_wire = args.wire_driver is not None and not args.correctness
    require(not use_wire or args.protocol == 2,
            "--wire-driver performance supports RESP2 only; correctness still checks RESP2 and RESP3")
    require(1024 <= args.large_bytes <= 16 * 1024 * 1024 and args.range_count > 0,
            "large-bytes must be 1024..16777216 and range-count must be positive")
    if args.server_cpus and args.client_cpus:
        require(not (set(args.server_cpus) & set(args.client_cpus)), "CPU affinities overlap")
    if args.client_cpus:
        os.sched_setaffinity(0, args.client_cpus)
    args.server = args.server.resolve(strict=True)
    if use_wire:
        args.wire_driver = args.wire_driver.resolve(strict=True)
        require(args.wire_driver.is_file(), "--wire-driver must name an existing binary file")
    args.out = args.out.resolve()
    args.out.parent.mkdir(parents=True, exist_ok=True)
    storage = (args.storage or args.out.parent / "tcp-probe-stores").resolve()
    storage.mkdir(parents=True, exist_ok=True)
    identity = {"server": str(args.server), "server_sha256": sha256(args.server),
                "driver_sha256": sha256(Path(__file__)), "pid": os.getpid(),
                "client_cpus": sorted(os.sched_getaffinity(0)),
                "server_cpus": args.server_cpus, "connection_limit": args.connection_limit,
                "driver_mode": "rust_wire" if use_wire else "python",
                "wire_driver_requested": str(args.wire_driver) if args.wire_driver is not None else None,
                "wire_driver_used": use_wire,
                "wire_driver_sha256": sha256(args.wire_driver) if use_wire else None,
                "measurement_scope": ("Python RESP2 / RESP3 correctness; no performance measurement"
                                      if args.correctness else
                                      "one Rust TCP client; Rust full pipeline exchange and byte verification"
                                      if use_wire else
                                      "one Python TCP client; full pipeline exchange and semantic reply validation"),
                "artifact_policy": "successful temporary stores removed after result emission; failures retained"}
    for cardinality in ([None] if args.correctness else args.cardinality):
        directory = Path(tempfile.mkdtemp(prefix="session-b-pop-", dir=storage))
        started = datetime.now(timezone.utc).isoformat()
        args._measurement = None
        try:
            if args.correctness:
                row = correctness(args, directory)
            elif args.case in EXPIRY_CASES:
                row = performance_expiry(args, directory, cardinality)
            elif args.case in LIST_CASES:
                row = performance_list(args, directory, cardinality)
            else:
                row = performance(args, directory, cardinality)
            emit(args.out, {**identity, **row, "started_at_utc": started,
                            "finished_at_utc": datetime.now(timezone.utc).isoformat(), "status": "passed"})
        except BaseException as failure:
            emit(args.out, {**identity, "started_at_utc": started, "mode": args.mode,
                            "case": args.case, "cardinality": cardinality,
                            "large_bytes": args.large_bytes, "range_count": args.range_count,
                            "kind": "correctness" if args.correctness else "performance",
                            "status": "failed", "retained_directory": str(directory),
                            "error": repr(failure), "traceback": traceback.format_exc(),
                            "measurement": args._measurement,
                            "observations": getattr(args, "_observations", None)})
            raise
        else:
            shutil.rmtree(directory)


if __name__ == "__main__":
    main()
