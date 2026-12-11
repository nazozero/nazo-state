#!/usr/bin/env python3
"""Verify and summarize the separate idle-library panel, without running an ELF."""

import argparse
from functools import lru_cache
import hashlib
import io
import json
from pathlib import Path
import random
import re
import statistics


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def read_json(path):
    def bad(value):
        raise ValueError("non-finite JSON: " + value)
    return json.loads(Path(path).read_text(), parse_constant=bad)


def response(text):
    source = io.BytesIO(text.encode())
    def one():
        line = source.readline()
        require(line.endswith(b"\r\n"), "truncated RESP line")
        tag, rest = line[:1], line[1:-2]
        if tag == b"+":
            return ("simple", rest)
        if tag == b":":
            return int(rest)
        if tag == b"$":
            size = int(rest)
            if size == -1:
                return None
            require(size >= 0, "invalid RESP bulk size")
            value = source.read(size)
            require(len(value) == size and source.read(2) == b"\r\n", "truncated RESP bulk")
            return value
        if tag == b"*":
            count = int(rest)
            require(0 <= count <= 10000, "invalid or excessive RESP aggregate")
            return [one() for _ in range(count)]
        raise ValueError("unexpected RESP kind in retention proof")
    result = one()
    require(source.read() == b"", "trailing RESP bytes")
    return result


def fields(values):
    require(isinstance(values, list) and len(values) % 2 == 0, "invalid field sequence")
    result = {}
    for index in range(0, len(values), 2):
        key = values[index]
        require(isinstance(key, bytes) and key not in result, "duplicate/non-bulk field")
        result[key] = values[index + 1]
    return result


def state_proof(value, libraries):
    require(value.get("verified") is True and value.get("libraries") == value.get("functions") == libraries
        and value.get("running_function") is False, "public roster proof missing")
    observed = {}
    roster = response(value["list_resp2"])
    require(isinstance(roster, list) and len(roster) == libraries, "wrong public library count")
    for library in roster:
        row = fields(library)
        require(row[b"engine"] == b"LUA" and isinstance(row[b"functions"], list)
            and len(row[b"functions"]) == 1 and row[b"library_name"] not in observed,
            "wrong library/function identity")
        function = fields(row[b"functions"][0])
        require(function[b"description"] is None and function[b"flags"] == [("simple", b"no-writes")],
            "public function declaration differs")
        observed[row[b"library_name"]] = function[b"name"]
    expected = {f"pr158_d_retained_library_{index:02}".encode():
        f"pr158_d_retained_function_{index:02}".encode() for index in range(libraries)}
    require(observed == expected, "public library/function roster differs")
    stats = fields(response(value["stats_resp2"]))
    require(stats[b"running_script"] is None, "public STATS reports active execution")
    lua = fields(fields(stats[b"engines"])[b"LUA"])
    require(lua[b"libraries_count"] == lua[b"functions_count"] == libraries, "public STATS counts differ")


def memory_proof(value, pid):
    require(value["pid"] == pid and value["source"] == f"/proc/{pid}/smaps_rollup", "memory PID identity differs")
    for field, name in (("rss_kib", "Rss"), ("pss_kib", "Pss")):
        matches = re.findall(r"^" + name + r":\s+(\d+)\s+kB$", value["raw"], re.MULTILINE)
        require(len(matches) == 1 and type(value[field]) is int
            and value[field] == int(matches[0]) > 0, "raw smaps differs from memory quantity")
    return {key: value[key] for key in ("rss_kib", "pss_kib")}


@lru_cache(maxsize=16)
def payload_digest(index, size):
    payload = bytes((offset * 73 + index * 17 + 19) % 256 for offset in range(size))
    return hashlib.sha1(payload).hexdigest()


def validate_result(result, plan, protocol):
    idle = protocol["idle"]
    require(result.get("schema") == "pr158.lua-retention-idle.v1" and result.get("status") == "ok", "wrong idle result schema/status")
    for key in ("path", "mode", "workload", "catalog_state"):
        require(result.get(key) == plan[key], "idle result differs from plan: " + key)
    require(result.get("label") == plan["role"] and result.get("protocol") == "RESP2"
        and result.get("connections") == result.get("pipeline") == 1, "request/role contract differs")
    require(result.get("libraries") == idle["libraries"] and result.get("calls_per_library") == 1
        and result.get("payload_bytes_per_library") == idle["payload_bytes_per_library"]
        and result.get("payload_pattern") == idle["payload_pattern"], "idle input contract differs")
    require(result.get("all_replies_verified") is True and result.get("final_state_verified") is True,
        "reply/final-state verification absent")
    if plan["path"] == "embedded":
        require(result.get("embedded_api") == "command" and result.get("shards") == 4
            and result["driver_pid"] == result["target_pid"], "embedded process/API identity differs")
    else:
        require(result.get("embedded_api") is None and result.get("shards") is None
            and result.get("tcp_pid_verified_by_info") is True, "TCP PID/API evidence differs")
    state_proof(result["before_fill"], idle["libraries"])
    state_proof(result["after_idle"], idle["libraries"])
    calls = result["calls"]
    require(len(calls) == idle["libraries"], "not exactly sixteen calls")
    for index, call in enumerate(calls):
        payload_bytes = idle["payload_bytes_per_library"]
        expected_sha1 = payload_digest(index, payload_bytes)
        require(call["library_index"] == index and call["library"] == f"pr158_d_retained_library_{index:02}"
            and call["function"] == f"pr158_d_retained_function_{index:02}"
            and call["payload_bytes"] == payload_bytes and call["payload_sha1"] == expected_sha1
            and call["reply_verified"] is True, "fill call identity/digest differs")
        require(response(call["reply_resp2"]) == [payload_bytes, expected_sha1.encode()], "raw fill reply differs")
        require(type(call["call_elapsed_ns"]) is int and call["call_elapsed_ns"] > 0, "invalid diagnostic call duration")
    snapshots = result["snapshots"]
    require(len(snapshots) == 3, "idle snapshot count differs")
    observed = {}
    previous = 0
    for scheduled, snapshot in zip(idle["scheduled_idle_offsets_ms"], snapshots):
        require(snapshot["scheduled_offset_ms"] == scheduled, "idle snapshot order differs")
        start, finish = snapshot["capture_started_ns"], snapshot["capture_finished_ns"]
        require(type(start) is type(finish) is int and start >= max(previous, scheduled * 1_000_000)
            and finish >= start, "invalid actual idle capture interval")
        target = memory_proof(snapshot["target"], result["target_pid"])
        driver = memory_proof(snapshot["driver"], result["driver_pid"])
        if result["target_pid"] == result["driver_pid"]:
            require(snapshot["target"] == snapshot["driver"], "same-process memory snapshots differ")
        observed[scheduled] = {"target": target, "driver": driver,
            "capture_started_ns": start, "capture_finished_ns": finish}
        previous = finish
    return observed


def analyze_panel(directory, protocol):
    directory = Path(directory)
    meta = read_json(directory / "metadata.json")
    plan = read_json(directory / "plan.json")
    completion = read_json(directory / "complete.json")
    records = [json.loads(line) for line in (directory / "runs.jsonl").read_text().splitlines()]
    args = meta["arguments"]
    aa = meta["aa"]
    require(type(aa) is bool and meta["schema"] == "pr158.lua-paired-run.v1", "wrong runner metadata")
    require(args["blocks"] == protocol["blocks_per_panel"] and args["seed"] == protocol["seed"]
        and args["paths"].split(",") == protocol["paths"] and args["modes"] == "memory"
        and args["workloads"] == protocol["idle"]["workload"] and args["catalog_state"] == "as-is",
        "idle runner arguments differ from declaration")
    require(len(plan) == len(records) == completion["cells"] == protocol["idle"]["expected_aa_cells"]
        and completion["status"] == "complete", "idle panel incomplete")
    for role, commit in (("parent", protocol["parent_commit"]),
                         ("peer", protocol["parent_commit"] if aa else protocol["candidate_commit"])):
        identity = meta[role + "_identity"]
        require(identity["commit"] == commit, "role production commit differs")
        for kind in ("driver", "server"):
            require(meta["roles"][role][kind + "_sha256"] == identity["executables"][kind]["sha256"], "role ELF identity differs")
    cases = [(path, "memory", protocol["idle"]["workload"]) for path in protocol["paths"]]
    expected = []
    rng = random.Random(protocol["seed"])
    for block in range(protocol["blocks_per_panel"]):
        shuffled = cases.copy(); rng.shuffle(shuffled)
        for path, mode, workload in shuffled:
            ordinal = cases.index((path, mode, workload))
            order = ("parent", "peer") if (block + ordinal) % 2 == 0 else ("peer", "parent")
            expected.extend({"path": path, "mode": mode, "workload": workload,
                "catalog_state": "as-is", "block": block, "role": role} for role in order)
    require(plan == expected, "idle plan differs from fixed balanced order")
    cells = []
    for index, (planned, record) in enumerate(zip(plan, records)):
        require(all(record[key] == value for key, value in planned.items())
            and record["cell"] == index and record["exit_code"] == 0, "cell identity/exit differs")
        require(not (directory / f"cell-{index:04d}/failure.json").exists(), "cell has failure receipt")
        output = directory / f"cell-{index:04d}/driver.stdout"
        result = read_json(output)
        require(result == record["result"], "driver stdout differs from raw row")
        snapshots = validate_result(result, planned, protocol)
        cells.append({**planned, "cell": index, "valid": True, "snapshots": snapshots,
            "driver_stdout_sha256": digest(output), "diagnostic_call_durations_ns": [call["call_elapsed_ns"] for call in result["calls"]]})
    summaries = []
    for path in protocol["paths"]:
        pairs = []
        for block in range(protocol["blocks_per_panel"]):
            roles = {cell["role"]: cell for cell in cells if cell["path"] == path and cell["block"] == block}
            require(set(roles) == {"parent", "peer"}, "pair role missing")
            pairs.append({"block": block, "valid": True, "attribution_offset_ms": 500,
                **{role: cell["snapshots"][500]["target"] for role, cell in roles.items()},
                "auxiliary_snapshots": {role: cell["snapshots"] for role, cell in roles.items()}})
        metrics = {}
        for metric in ("rss_kib", "pss_kib"):
            ratios = [pair["peer"][metric] / pair["parent"][metric] for pair in pairs]
            metrics[metric] = {"ratios_peer_over_parent": ratios, "median_peer_over_parent": statistics.median(ratios)}
        summaries.append({"path": path, "valid": True, "attribution_offset_ms": 500,
            "pairs": pairs, "all_rounds": metrics})
    return {"schema": "pr158.lua-retention-idle-analysis.v1", "valid": True,
        "comparison": "A/A" if aa else "A/B", "planned_cells": len(plan), "observed_cells": len(cells),
        "cases": summaries, "cells": cells, "source_hashes": {name: digest(directory / name)
            for name in ("metadata.json", "plan.json", "complete.json", "runs.jsonl")},
        "scope": "sixteen fill timings are diagnostic only; memory is complete process; no baseline subtraction or allocation-count inference"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("panel", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    protocol = read_json(Path(__file__).with_name("retention_protocol.json"))
    args.output.mkdir(parents=True, exist_ok=False)
    try:
        summary = analyze_panel(args.panel, protocol)
    except Exception as error:
        summary = {"schema": "pr158.lua-retention-idle-analysis.v1", "valid": False,
            "error": repr(error), "scope": "partial raw panel remains unchanged"}
    summary["analyzer_sha256"] = digest(__file__)
    (args.output / "summary.json").write_text(json.dumps(summary, indent=2, allow_nan=False) + "\n")
    print(json.dumps({"valid": summary["valid"], "output": str(args.output)}))
    return 0 if summary["valid"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
