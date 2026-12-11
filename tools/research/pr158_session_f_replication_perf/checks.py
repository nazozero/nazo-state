"""Independent receipt checks; importing this module starts no database process."""
from __future__ import annotations

import csv
import json
import math
from pathlib import Path
import statistics

from build import require


def wire(*arguments):
    parts = [argument if isinstance(argument, bytes) else str(argument).encode() for argument in arguments]
    return b"*%d\r\n" % len(parts) + b"".join(b"$%d\r\n" % len(part) + part + b"\r\n" for part in parts)


def key(index):
    return f"f-repl:k{index:07d}"


def info_fields(value):
    if isinstance(value, bytes):
        value = value.decode("utf-8")
    result = {}
    for line in value.splitlines():
        if line and not line.startswith("#"):
            name, separator, field = line.partition(":")
            require(separator and name not in result, "ambiguous INFO field")
            result[name] = field
    return result


def client_rows(value):
    if isinstance(value, bytes):
        value = value.decode("utf-8")
    result = []
    for line in value.splitlines():
        row = dict(item.split("=", 1) for item in line.split())
        require(all(name in row for name in ("id", "flags", "addr", "laddr")), "incomplete CLIENT identity")
        result.append(row)
    require(len({row["id"] for row in result}) == len(result), "duplicate CLIENT id")
    return result


def number(fields, name):
    result = int(fields[name])
    require(0 <= result <= (1 << 63) - 1, "negative or oversized offset/count: " + name)
    return result


def replication_client(rows, flag):
    found = [row for row in rows if flag in row["flags"]]
    require(len(found) == 1, "expected exactly one replication transport: " + flag)
    return {name: found[0][name] for name in ("id", "addr", "laddr")}


def check_snapshot(snapshot, primary_port, replica_port):
    """Snapshots query INFO then ROLE on primary, followed by INFO then ROLE on follower."""
    primary, role = snapshot["primary_info"], snapshot["primary_role"]
    require(primary["role"] == "master", "primary INFO role")
    require(isinstance(role, list) and len(role) == 3 and role[0] == "master"
            and type(role[1]) is int and isinstance(role[2], list), "primary ROLE shape")
    offset = number(primary, "master_repl_offset")
    require(offset <= role[1], "primary ROLE offset regressed after INFO")
    count = int(replica_port is not None)
    require(number(primary, "connected_slaves") == count and len(role[2]) == count, "primary roster count")
    peers = {name for name in primary if name.startswith("slave") and name[5:].isdigit()}
    require(peers == ({"slave0"} if count else set()), "unexpected primary INFO peer")
    require(len(primary["master_replid"]) == 40 and all(c in "0123456789abcdef" for c in primary["master_replid"]),
            "invalid primary replication identity")
    identity = {"replid": primary["master_replid"], "primary_offset": offset}
    if not count:
        require(not any("S" in row["flags"] or "M" in row["flags"] for row in snapshot["primary_clients"]),
                "standalone has a replication transport")
        return identity
    peer = dict(item.split("=", 1) for item in primary["slave0"].split(","))
    require(peer["ip"] == "127.0.0.1" and int(peer["port"]) == replica_port and peer["state"] == "online",
            "primary INFO peer identity/state")
    advertised = role[2][0]
    require(isinstance(advertised, list) and len(advertised) == 3 and advertised[0] == "127.0.0.1"
            and isinstance(advertised[1], str) and int(advertised[1]) == replica_port
            and isinstance(advertised[2], str), "primary ROLE peer shape/address")
    acknowledged = int(advertised[2])
    require(0 <= int(peer["offset"]) <= acknowledged, "peer acknowledgement regressed across primary snapshots")
    follower, follower_role = snapshot["replica_info"], snapshot["replica_role"]
    require(follower["role"] == "slave" and follower["master_host"] == "127.0.0.1"
            and int(follower["master_port"]) == primary_port and follower["master_link_status"] == "up"
            and follower["slave_read_only"] == "1" and follower["master_replid"] == primary["master_replid"]
            and number(follower, "connected_slaves") == 0, "follower INFO identity/state")
    require(isinstance(follower_role, list) and len(follower_role) == 5
            and follower_role[:4] == ["slave", "127.0.0.1", primary_port, "connected"]
            and type(follower_role[4]) is int, "follower ROLE shape/address/state")
    applied = number(follower, "slave_repl_offset")
    require(acknowledged <= applied <= follower_role[4], "follower application/ROLE offset ordering")
    master_client = replication_client(snapshot["primary_clients"], "S")
    slave_client = replication_client(snapshot["replica_clients"], "M")
    require(master_client["laddr"] == f"127.0.0.1:{primary_port}" and slave_client["addr"] == master_client["laddr"]
            and master_client["addr"] == slave_client["laddr"], "replication CLIENT transport endpoints disagree")
    identity.update(replica_offset=applied, primary_transport=master_client, replica_transport=slave_client)
    return identity


def check_continuity(before, after):
    require(before.keys() == after.keys(), "replication topology changed")
    for name in before:
        require(after[name] >= before[name] if name.endswith("_offset") else after[name] == before[name],
                "replication identity changed or offset regressed: " + name)


def check_history(first, second, mature):
    """Called only for two consecutive INFO observations with the same offset."""
    require(number(first, "master_repl_offset") == number(second, "master_repl_offset"), "unstable history observation")
    fields = ("repl_backlog_size", "repl_backlog_histlen", "repl_backlog_first_byte_offset")
    require(all(first[name] == second[name] for name in fields), "published backlog fields changed at one cursor")
    size, length, begin = (number(second, name) for name in fields)
    require(size == 1048576 and length <= size, "backlog policy differs")
    offset = number(second, "master_repl_offset")
    if length:
        require(begin >= 1 and begin - 1 + length == offset, "backlog interval identity")
    if mature:
        require(begin > 1 and 1048576 - 131072 <= length <= size and offset > length,
                "fixed priming did not prove mature retained history and eviction")
    return {"offset": offset, "first": begin, "histlen": length, "size": size, "mature": mature}


def replay_final(generation):
    require(type(generation) is int and 0 <= generation < 1 << 64, "generation range")
    values = [0] * 64
    # Independent bounded replay, rather than the driver's closed-form remainder.
    for write in range(max(1, generation - 63), generation + 1):
        values[(write - 1) % 64] = write
    request = b"".join(wire("GET", key(index)) for index in range(64))
    expected = b"".join(b"$32\r\n" + f"{value:032d}".encode() + b"\r\n" for value in values)
    return values, request, expected


def verify_bytes(directory, label, generation):
    values, request, expected = replay_final(generation)
    for suffix, wanted in (("request", request), ("expected", expected), ("response", expected)):
        require((Path(directory) / f"{label}.{suffix}.bin").read_bytes() == wanted,
                "independent final generation bytes failed: " + label + "." + suffix)
    return values


def read_histogram(path, count):
    rows = [tuple(map(int, line.split())) for line in Path(path).read_text().splitlines()]
    require(all(len(row) == 2 and row[0] >= 0 and row[1] > 0 for row in rows), "invalid histogram row")
    require(all(left[0] < right[0] for left, right in zip(rows, rows[1:])), "unordered histogram")
    require(sum(row[1] for row in rows) == count, "raw histogram sample count")
    rank = math.ceil(count * 99 / 100)
    for upper, frequency in rows:
        rank -= frequency
        if rank <= 0:
            return upper / 1000
    require(count == 0, "missing histogram quantile")
    return None


def verify_driver(directory, case, plan):
    directory = Path(directory)
    result = json.loads((directory / "driver-result.json").read_text())
    require(result["reportable"] is True and result["debug_assertions"] is False
            and result["final_state_verified"] is True and result["replica_verified"] is case["replica"],
            "driver profile/final verification contract")
    for name in ("pipeline", "window_batches", "keys", "value_bytes", "min_windows"):
        require(result[name] == plan[name], "driver constant differs: " + name)
    minimum = plan[case["mode"] + "_seconds"]
    require(result["min_seconds"] == minimum and result["max_seconds"] == plan["max_cell_seconds"]
            and minimum <= result["seconds"] <= plan["max_cell_seconds"], "driver duration contract")
    cycles, samples, commands = result["cycles"], result["local_samples"], result["data_commands"]
    require(type(cycles) is int and cycles >= plan["min_windows"] and samples == cycles * 32
            and commands == samples * 16 and result["cycle_samples"] == cycles, "window/sample contract")
    writes_per_batch = {"set": 16, "mixed50": 8, "get": 0}[case["workload"]]
    writes, reads = samples * writes_per_batch, commands - samples * writes_per_batch
    generation = (4 + samples) * writes_per_batch
    require(result["data_writes"] == writes and result["final_generation"] == generation, "measured generation count")
    values = verify_bytes(directory, "final-primary", generation)
    if case["replica"]:
        verify_bytes(directory, "final-replica", generation)
    require(values == result["final_state"], "driver final model disagrees with replay")
    wait_count = cycles if case["replica"] else 0
    require(result["wait_samples"] == wait_count, "WAIT sample count")
    for name, count in (("local", samples), ("wait", wait_count), ("cycle", cycles)):
        require(read_histogram(directory / (name + ".hist"), count) == result[name + "_p99_us"],
                "reported P99 differs from raw histogram: " + name)
    set_size, get_size = len(wire("SET", key(0), b"0" * 32)), len(wire("GET", key(0)))
    data_requests, data_replies = writes * set_size + reads * get_size, writes * 5 + reads * 39
    require(result["data_request_bytes"] == data_requests and result["data_response_bytes"] == data_replies,
            "exact ordinary data protocol accounting")
    wait_size, info_size = len(wire("WAIT", "1", "5000")), len(wire("INFO", "replication"))
    require(result["wait_request_bytes"] == wait_count * wait_size and result["wait_response_bytes"] == wait_count * 4,
            "exact WAIT protocol accounting")
    queries = requests = largest_request = largest_delta = rows = 0
    previous = None
    with (directory / "offsets.csv").open() as stream:
        for raw in csv.DictReader(stream):
            row = {name: int(value) for name, value in raw.items()}
            require(row["window"] == rows, "missing or duplicate raw window")
            expected_requests = data_requests // cycles
            if case["replica"]:
                require(row["before"] >= 0 and row["target"] >= row["before"]
                        and (previous is None or row["before"] == previous)
                        and row["target"] - row["before"] <= plan["max_window_replication_bytes"]
                        and row["applied"] >= row["target"] and row["polls"] >= 1,
                        "completed prefix receipt failed")
                largest_delta = max(largest_delta, row["target"] - row["before"])
                queries += 1 + row["polls"]
                expected_requests += wait_size + info_size * (1 + row["polls"])
                previous = row["target"]
            else:
                require([row[name] for name in ("before", "target", "applied", "polls")] == [-1, -1, -1, 0],
                        "standalone receipt contains replication work")
            require(row["request_bytes"] == expected_requests <= plan["max_window_request_bytes"],
                    "whole-window request accounting/bound")
            requests += expected_requests
            largest_request = max(largest_request, expected_requests)
            rows += 1
    require(rows == cycles and result["offset_queries"] == queries
            and result["observer_request_bytes"] == queries * info_size
            and result["observer_response_bytes"] >= queries * 8
            and result["total_request_bytes"] == requests
            and requests == data_requests + wait_count * wait_size + queries * info_size
            and result["max_window_request_bytes"] == largest_request and result["max_offset_delta"] == largest_delta,
            "raw aggregate observation accounting")
    require(math.isclose(result["commands_per_second"], commands / result["seconds"], rel_tol=1e-12),
            "throughput denominator differs from completed interval")
    return result


def paired_summary(pairs, plan, replicated):
    """Input pairs are (A receipt, B receipt); every ratio remains in output."""
    metrics = {"throughput": ("commands_per_second", "throughput"), "service_cpu": ("service_cpu_per_command", "cpu"),
               "client_cpu": ("client_cpu_per_command", "cpu"), "total_cpu": ("total_cpu_per_command", "cpu"),
               "local_p99": ("local_p99_us", "p99"), "cycle_p99": ("cycle_p99_us", "p99")}
    if replicated:
        metrics["wait_p99"] = ("wait_p99_us", "p99")
    require(len(pairs) == plan["pairs"], "missing paired cells")
    result = {}
    for name, (field, bound_name) in metrics.items():
        ratios = [b[field] / a[field] for a, b in pairs]
        require(all(math.isfinite(ratio) and ratio > 0 for ratio in ratios), "invalid paired ratio: " + name)
        low, high = plan["aa_bounds"][bound_name]
        median = statistics.median(ratios)
        dispersion = max(ratios) / min(ratios)
        dispersion_bound = plan["aa_dispersion"].get(name)
        result[name] = {"ratios": ratios, "median": median, "median_bounds": [low, high],
                        "median_passed": low <= median <= high, "dispersion": dispersion,
                        "dispersion_bound": dispersion_bound,
                        "dispersion_passed": dispersion_bound is None or dispersion <= dispersion_bound,
                        "raw_pair_outliers": [index for index, ratio in enumerate(ratios) if not low <= ratio <= high]}
    return {"metrics": result, "passed": all(row["median_passed"] and row["dispersion_passed"] for row in result.values())}


def schedule(cases, pairs):
    """Rotate cases but choose arm order by original index, preserving 3/3 balance."""
    for pair in range(pairs):
        for step in range(len(cases)):
            index = (step + pair) % len(cases)
            yield pair, cases[index], ("A", "B") if (pair + index) % 2 == 0 else ("B", "A")
