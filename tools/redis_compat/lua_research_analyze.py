#!/usr/bin/env python3
"""Independently check and summarize complete lua_research.py panels.

Usage: lua_research_analyze.py PANEL [PANEL ...] --output DIRECTORY

Every histogram entry and planned parent/peer pair is accounted for. Each
panel remains separate, including A/A calibration and A/B comparisons. Invalid
or missing observations remain visible and prevent an all-round statistic for
the affected case; no adverse value is removed and no A/A correction is made.
The analyzer does not run binaries, repeat requests, or infer feature parity.
"""

import argparse
from collections import defaultdict
from datetime import datetime, timezone
import hashlib
import itertools
import json
import math
from pathlib import Path
import re
import statistics


CASE_FIELDS = ("path", "mode", "workload")
PAIR_FIELDS = (
    "protocol", "connections", "pipeline", "embedded_api", "shards",
    "requested_seconds", "requested_min_samples", "warmup_samples",
    "internal_incr_per_command", "loop_iterations",
)
BRIDGE_PAIR_FIELDS = (
    "internal_acl_checks_per_command", "binary_payload_bytes", "binary_payload_pattern",
    "binary_reply_verification", "internal_set_get_per_command",
)
CATALOG_STATES = ("as-is", "public-command")
CATALOG_PRIME_CONTRACT = {
    "schema": "pr158.command-catalog-prime.v1", "verified": True,
    "requests": [["COMMAND"], ["COMMAND", "COUNT"]],
    "position": "before_prepare_cold_and_warmup", "top_level_commands": 461,
    "total_rows_including_subcommands": 693, "row_fields": 10,
    "inventory_sha1": "326c3a7eb5eadcc8f8d4844da85fd9f16af088f1",
    "inventory_format": "sorted lowercase name + NUL + signed decimal arity + LF",
    "command_count_verified": True,
}
AA_BOUNDS = {"commands_per_second": (0.95, 1.05), "cpu_ns_per_op": (0.95, 1.05), "p99_us": (0.85, 1.15)}
METRICS = (
    "commands_per_second", "p50_us", "p99_us", "max_us", "cpu_ns_per_op",
    "driver_cpu_ns_per_op", "cold_command_ns", "setup_seconds", "warmup_seconds",
    "rss_before_kib", "rss_after_kib", "pss_before_kib", "pss_after_kib",
    "driver_rss_before_kib", "driver_rss_after_kib",
    "driver_pss_before_kib", "driver_pss_after_kib", "latency_sample_capacity_bytes",
)
REL_TOL = 1e-12
ABS_TOL = 1e-9


class EvidenceError(ValueError):
    pass


def require(condition, message):
    if not condition:
        raise EvidenceError(message)


def parse_json(raw):
    def invalid_constant(value):
        raise EvidenceError(f"non-finite JSON constant: {value}")
    return json.loads(raw, parse_constant=invalid_constant)


def read_json(path):
    return parse_json(Path(path).read_text())


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def integer(value, name, minimum=0):
    require(type(value) is int and value >= minimum, f"{name}: expected integer >= {minimum}")
    return value


def number(value, name, minimum=0):
    require(type(value) in (int, float) and math.isfinite(value) and value >= minimum,
            f"{name}: expected finite number >= {minimum}")
    return value


def matches_number(actual, expected, name):
    number(actual, name)
    require(math.isclose(actual, expected, rel_tol=REL_TOL, abs_tol=ABS_TOL),
            f"{name}: declared {actual!r}, recomputed {expected!r}")


def histogram_quantiles(histogram, samples):
    require(isinstance(histogram, list) and histogram, "missing/empty latency histogram")
    total, previous = 0, -1
    for index, pair in enumerate(histogram):
        require(isinstance(pair, list) and len(pair) == 2, f"histogram[{index}]: expected [ns, count]")
        ns = integer(pair[0], f"histogram[{index}].ns")
        count = integer(pair[1], f"histogram[{index}].count", 1)
        require(ns > previous, f"histogram[{index}]: values must be strictly ascending")
        previous, total = ns, total + count
    require(total == samples, f"histogram count {total} differs from samples {samples}")
    ranks = {p: (samples * p + 99) // 100 for p in (50, 99)}
    found, cumulative = {}, 0
    for ns, count in histogram:
        cumulative += count
        for p, rank in ranks.items():
            if p not in found and cumulative >= rank:
                found[p] = ns
    return found[50], found[99], histogram[-1][0]


def cpu_measurement(result, samples, owner):
    raw = result["process_cpu_samples_ns"]
    before, after = raw[owner + "_before"], raw[owner + "_after"]
    declared_delta = result[owner + "_cpu_ns"]
    metric = "cpu_ns_per_op" if owner == "target" else "driver_cpu_ns_per_op"
    if before is None and after is None:
        require(declared_delta is None and result[metric] is None,
                f"{owner}: unavailable raw clock has a declared CPU result")
        return None
    integer(before, owner + "_before")
    integer(after, owner + "_after")
    require(after >= before, f"{owner}: CPU clock went backwards")
    delta = after - before
    require(type(declared_delta) is int and declared_delta == delta,
            f"{owner}_cpu_ns: declared {declared_delta!r}, raw difference {delta}")
    per_op = delta / samples
    matches_number(result[metric], per_op, metric)
    return per_op


def catalog_contract(result, state):
    require(state in CATALOG_STATES, "unknown planned catalog state")
    require(result.get("catalog_state", "as-is") == state, "driver catalog state differs from plan")
    prime = result.get("catalog_prime")
    if state == "as-is":
        require(prime is None, "as-is driver unexpectedly declares COMMAND preprocessing")
        return {"catalog_state": state}
    require(isinstance(prime, dict), "missing public COMMAND preprocessing evidence")
    for key, value in CATALOG_PRIME_CONTRACT.items():
        require(type(prime.get(key)) is type(value) and prime[key] == value,
                f"COMMAND preprocessing contract mismatch: {key}")
    integer(prime.get("command_reply_bytes"), "COMMAND reply bytes", 1)
    fingerprint = prime.get("command_reply_sha1")
    require(isinstance(fingerprint, str) and re.fullmatch(r"[0-9a-f]{40}", fingerprint), "invalid COMMAND reply fingerprint")
    number(prime.get("preprocessing_seconds"), "COMMAND preprocessing seconds")
    return {"catalog_state": state, "catalog_prime": {key: prime[key]
        for key in (*CATALOG_PRIME_CONTRACT, "command_reply_bytes", "command_reply_sha1")}}


def analyze_cell(record, line, panel, plan):
    cell = {"line": line, "cell": record.get("cell"), "errors": [], "measurements": {}}
    result = record.get("result")
    cell["contract"] = {key: result.get(key) for key in PAIR_FIELDS} if isinstance(result, dict) else {}
    if isinstance(result, dict) and any(key in result for key in BRIDGE_PAIR_FIELDS):
        cell["contract"].update({key: result.get(key) for key in BRIDGE_PAIR_FIELDS})
    try:
        index = integer(record["cell"], "cell")
        require(index == line - 1, f"JSONL line {line}: cell index {index} is not its planned ordinal")
        require(index < len(plan), f"cell {index} is outside the plan")
        expected = plan[index]
        require(isinstance(expected, dict), "planned cell is not an object")
        cell.update({key: record.get(key) for key in (*CASE_FIELDS, "block", "role")})
        require(all(record.get(key) == expected.get(key) for key in (*CASE_FIELDS, "block", "role")),
                "record identity differs from plan")
        require(type(record.get("exit_code")) is int and record["exit_code"] == 0,
                f"driver exit_code={record.get('exit_code')!r}")
        require(isinstance(result, dict), "result is not an object")
        require(result.get("schema") == "pr158.lua-path-bench.v1", "unsupported driver schema")
        require(result.get("status") == "ok", f"driver status={result.get('status')!r}: {result.get('error')}")
        require(all(result.get(key) == expected[key] for key in CASE_FIELDS), "driver case differs from plan")
        state = expected.get("catalog_state", "as-is")
        require(record.get("catalog_state", "as-is") == state, "record catalog state differs from plan")
        cell["catalog_state"] = state
        cell["contract"].update(catalog_contract(result, state))
        require(result.get("label") == expected["role"], "driver label differs from role")
        require(all(key in result for key in PAIR_FIELDS), "driver is missing runtime/request contract fields")
        stdout = panel / f"cell-{index:04d}" / "driver.stdout"
        require(read_json(stdout) == result, "driver.stdout differs from runs.jsonl result")
        cell["driver_stdout"] = {"path": str(stdout), "sha256": digest(stdout)}
        samples = integer(result["samples"], "samples", 1)
        seconds = number(result["seconds"], "seconds")
        require(seconds > 0, "measured seconds must be positive")
        require(result.get("all_replies_verified") is True and result.get("final_state_verified") is True,
                "driver did not report both reply and terminal-state verification")
        require(type(result.get("validated_measured_commands")) is int
                and result["validated_measured_commands"] == samples, "validated command count differs from samples")
        require(integer(result["cold_samples"], "cold_samples") ==
                integer(result["validated_cold_commands"], "validated_cold_commands") == 1,
                "cold command count mismatch")
        require(integer(result["warmup_samples"], "warmup_samples") ==
                integer(result["validated_warmup_commands"], "validated_warmup_commands"),
                "warmup verification count mismatch")
        require(samples >= integer(result["requested_min_samples"], "requested_min_samples", 1),
                "fewer samples than requested")
        if expected["path"] == "embedded" and expected["mode"] in ("write", "sync"):
            require(result.get("reopen_verified") is True, "embedded durable mode did not verify reopen")
        if expected["path"] == "tcp":
            require(result.get("tcp_pid_verified_by_info") is True, "TCP target PID was not verified")
        if expected["workload"] == "fcall_acl":
            require(result.get("internal_acl_checks_per_command") == 32, "ACL check count differs from the fixed 16 GET + 16 CONFIG GET contract")
        if expected["workload"] in ("fcall_bytes_small", "fcall_bytes_large"):
            size = 256 if expected["workload"] == "fcall_bytes_small" else 65536
            payload = bytes((index * 73 + 19) % 256 for index in range(size))
            require(result.get("binary_payload_bytes") == result.get("final_value_bytes") == size,
                    "binary payload byte count differs from workload")
            require(result.get("internal_set_get_per_command") == 1, "binary workload must execute one SET + GET per FCALL")
            require(result.get("final_value_sha1") == hashlib.sha1(payload).hexdigest(),
                    "terminal binary payload digest differs from the fixed complete byte pattern")
            if expected["path"] == "embedded":
                require(result.get("native_final_value_verified") is True, "direct native final bytes were not checked")
                if expected["mode"] in ("write", "sync"):
                    require(result.get("native_reopen_value_verified") is True, "direct native reopened bytes were not checked")
        p50, p99, maximum = histogram_quantiles(result["latency_histogram_ns_count"], samples)
        derived = {"commands_per_second": samples / seconds, "p50_us": p50 / 1000.0,
                   "p99_us": p99 / 1000.0, "max_us": maximum / 1000.0}
        for key, value in derived.items():
            matches_number(result[key], value, key)
        derived["cpu_ns_per_op"] = cpu_measurement(result, samples, "target")
        derived["driver_cpu_ns_per_op"] = cpu_measurement(result, samples, "driver")
        if expected["path"] == "embedded":
            require(result["target_pid"] == result["driver_pid"], "embedded target and driver PIDs differ")
            clocks = result["process_cpu_samples_ns"]
            require(all(clocks["target_" + when] == clocks["driver_" + when] for when in ("before", "after")),
                    "embedded target/driver clock readings differ")
        for prefix in ("", "driver_"):
            for when in ("before", "after"):
                memory = result[prefix + "memory_" + when]
                for kind in ("rss", "pss"):
                    value = memory[kind + "_kib"]
                    derived[f"{prefix}{kind}_{when}_kib"] = (
                        None if value is None else integer(value, f"{prefix}{kind}_{when}_kib"))
        for key in ("cold_command_ns", "latency_sample_capacity_bytes"):
            derived[key] = integer(result[key], key)
        for key in ("setup_seconds", "warmup_seconds"):
            derived[key] = number(result[key], key)
        require(derived["latency_sample_capacity_bytes"] >= samples * 8, "sample backing capacity is too small")
        if "p99_sample_count_gate" in result:
            require(result.get("p99_report_min_samples") == 10000
                and result["p99_sample_count_gate"] is (samples >= 10000), "driver P99 sample-count report disagrees with actual commands")
        cell.update(measurements=derived, samples=samples, seconds=seconds,
                    p99_reporting={"minimum_commands": 10000, "observed_commands": samples,
                        "sample_count_gate": samples >= 10000,
                        "scope": "observed P99 only" if samples < 10000 else "count floor met; no stability inference"},
                    raw_cpu_samples_ns=result["process_cpu_samples_ns"],
                    histogram={"entries": len(result["latency_histogram_ns_count"]),
                               "count": samples, "p50_ns": p50, "p99_ns": p99, "max_ns": maximum},
                    declared={key: result.get(key) for key in (
                        "commands_per_second", "p50_us", "p99_us", "max_us", "target_cpu_ns", "driver_cpu_ns",
                        "cpu_ns_per_op", "driver_cpu_ns_per_op", "mode_verified", "mode_source", "cpu_scope",
                        "latency_scope", "throughput_scope", "reopen_verified", "reopen_scope")})
    except (EvidenceError, KeyError, TypeError, ValueError, OSError) as error:
        cell["errors"].append(str(error))
    cell["valid"] = not cell["errors"]
    return cell


def ratio(peer, parent):
    if peer is None or parent is None:
        return None
    if parent == 0:
        return None
    value = peer / parent
    return value if math.isfinite(value) else None


def all_rounds(values):
    available = [value for value in values if value is not None]
    complete = bool(values) and len(available) == len(values)
    stats = {"planned_pairs": len(values), "available_pairs": len(available),
             "all_rounds_available": complete, "geometric_mean": None, "median": None, "min": None, "max": None}
    if complete:
        stats.update(geometric_mean=(0.0 if 0 in values else math.exp(math.fsum(map(math.log, values)) / len(values))),
                     median=statistics.median(values), min=min(values), max=max(values))
    return stats


def analyze_panel(directory):
    directory = Path(directory).resolve()
    out = {"directory": str(directory), "catalog_state": "as-is", "errors": [], "cells": [], "cases": []}
    metadata, plan = {}, []
    try:
        metadata, plan = read_json(directory / "metadata.json"), read_json(directory / "plan.json")
        require(isinstance(metadata, dict), "metadata must be an object")
        require(metadata.get("schema") == "pr158.lua-paired-run.v1", "unsupported runner schema")
        require(type(metadata.get("aa")) is bool, "metadata.aa must be a boolean")
        require(isinstance(plan, list) and plan, "plan must be a nonempty list")
        blocks = integer(metadata["arguments"]["blocks"], "blocks", 1)
        state = metadata["arguments"].get("catalog_state", "as-is")
        require(state in CATALOG_STATES, "invalid panel catalog state")
        out["catalog_state"] = state
        require(metadata.get("catalog_state", "as-is") == out["catalog_state"], "metadata catalog states differ")
        for index, cell in enumerate(plan):
            require(isinstance(cell, dict), f"plan[{index}] is not an object")
            require(type(cell.get("block")) is int and 0 <= cell["block"] < blocks, f"plan[{index}] invalid block")
            require(cell.get("role") in ("parent", "peer"), f"plan[{index}] invalid role")
            require(all(isinstance(cell.get(key), str) and cell[key] for key in CASE_FIELDS), f"plan[{index}] invalid case")
            require(cell.get("catalog_state", "as-is") == out["catalog_state"], f"plan[{index}] catalog state differs from panel")
        requested = []
        for field in ("paths", "modes", "workloads"):
            value = metadata["arguments"][field]
            require(isinstance(value, str) and value and all(value.split(",")), f"invalid requested {field}")
            requested.append(value.split(","))
        require({tuple(cell[key] for key in CASE_FIELDS) for cell in plan} == set(itertools.product(*requested)),
                "planned case set differs from requested paths/modes/workloads")
        roles = metadata["roles"]
        for kind in ("driver", "server"):
            if kind == "server" and not any(cell["path"] == "tcp" for cell in plan):
                continue
            hashes = [roles[role][kind + "_sha256"] for role in ("parent", "peer")]
            require(all(isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value) for value in hashes),
                    f"missing/invalid {kind} identity")
            require(not metadata["aa"] or hashes[0] == hashes[1], f"A/A uses different {kind} hashes")
    except (EvidenceError, KeyError, TypeError, ValueError, OSError) as error:
        out["errors"].append(f"metadata/plan: {error}")
    provenance_valid = not out["errors"]
    if not isinstance(metadata, dict):
        metadata = {}
    out["comparison"] = "A/A" if metadata.get("aa") is True else "A/B" if metadata.get("aa") is False else "unknown"
    out["roles"] = metadata.get("roles")
    out["identities"] = {role: metadata.get(role + "_identity") for role in ("parent", "peer")}
    out["arguments"] = metadata.get("arguments")
    if not isinstance(plan, list):
        plan = []
    by_index = {}
    try:
        with (directory / "runs.jsonl").open() as stream:
            for line, raw in enumerate(stream, 1):
                try:
                    record = parse_json(raw)
                    require(isinstance(record, dict), "record is not an object")
                    cell = analyze_cell(record, line, directory, plan)
                except (EvidenceError, ValueError) as error:
                    cell = {"cell": None, "line": line, "errors": [f"invalid JSONL record: {error}"], "valid": False}
                cell["raw_line_sha256"] = hashlib.sha256(raw.encode()).hexdigest()
                out["cells"].append(cell)
                index = cell.get("cell")
                if type(index) is int and index not in by_index:
                    by_index[index] = cell
                elif index is not None:
                    out["errors"].append(f"duplicate cell index {index}")
                    if type(index) is int and index in by_index:
                        by_index[index]["errors"].append("duplicate cell index in JSONL")
                        by_index[index]["valid"] = False
    except OSError as error:
        out["errors"].append(f"runs.jsonl: {error}")
    if out["catalog_state"] == "public-command":
        proofs = [cell.get("contract", {}).get("catalog_prime") for cell in out["cells"] if cell["valid"]]
        fingerprints = {(prime["command_reply_bytes"], prime["command_reply_sha1"])
                        for prime in proofs if isinstance(prime, dict)}
        if len(fingerprints) != 1 or any(prime is None for prime in proofs):
            out["errors"].append("public COMMAND replies differ across cells/roles or no valid proof exists")
    out["source_files"] = {}
    for name in ("metadata.json", "plan.json", "runs.jsonl", "complete.json"):
        path = directory / name
        if path.is_file():
            out["source_files"][name] = {"sha256": digest(path), "bytes": path.stat().st_size}
    try:
        completion = read_json(directory / "complete.json")
        require(isinstance(completion, dict), "complete.json must be an object")
        require(completion.get("status") == "complete" and completion.get("cells") == len(plan), "invalid complete.json")
        require(len(out["cells"]) == len(plan), "observed cell count differs from plan")
    except (EvidenceError, ValueError, OSError) as error:
        out["errors"].append(f"completion: {error}")
    groups = defaultdict(lambda: defaultdict(lambda: defaultdict(list)))
    out["failures"] = []
    for index, expected in enumerate(plan):
        failure = directory / f"cell-{index:04d}" / "failure.json"
        if failure.is_file():
            entry = {"cell": index, "path": str(failure)}
            try:
                entry.update(sha256=digest(failure), record=read_json(failure))
            except (ValueError, OSError) as error:
                entry["error"] = str(error)
            out["failures"].append(entry)
            out["errors"].append(f"cell {index} has a failure.json record")
        if (isinstance(expected, dict) and type(expected.get("block")) is int
                and expected.get("role") in ("parent", "peer")
                and all(isinstance(expected.get(key), str) for key in CASE_FIELDS)):
            groups[tuple(expected[key] for key in CASE_FIELDS)][expected["block"]][expected["role"]].append(index)
    for key, rounds in sorted(groups.items()):
        case = {**dict(zip(CASE_FIELDS, key)), "catalog_state": out["catalog_state"], "pairs": [], "all_rounds": {}, "errors": []}
        expected_blocks = list(range(metadata.get("arguments", {}).get("blocks", 0))) if provenance_valid else sorted(rounds)
        for block in expected_blocks:
            positions = rounds.get(block, {})
            pair = {"block": block, "cells": dict(positions), "errors": [], "ratios_peer_over_parent": {}}
            left = right = None
            if not provenance_valid:
                pair["errors"].append("panel metadata/plan identity validation failed")
            for role in ("parent", "peer"):
                ids = positions.get(role, [])
                if len(ids) != 1 or ids[0] not in by_index:
                    pair["errors"].append(f"missing or duplicate {role} cell")
                elif not by_index[ids[0]]["valid"]:
                    pair["errors"].append(f"invalid {role} cell {ids[0]}")
            if all(len(positions.get(role, [])) == 1 and positions[role][0] in by_index for role in ("parent", "peer")):
                left, right = (by_index[positions[role][0]] for role in ("parent", "peer"))
                if left.get("contract") != right.get("contract"):
                    pair["errors"].append("paired runtime/request contracts differ")
                pair["parent"] = left.get("measurements", {})
                pair["peer"] = right.get("measurements", {})
            for metric in METRICS:
                pair["ratios_peer_over_parent"][metric] = (
                    ratio(right["measurements"].get(metric), left["measurements"].get(metric))
                    if not pair["errors"] and left is not None and right is not None else None)
            case["pairs"].append(pair)
        for metric in METRICS:
            case["all_rounds"][metric] = all_rounds([pair["ratios_peer_over_parent"][metric] for pair in case["pairs"]])
        case["valid"] = bool(case["pairs"]) and all(not pair["errors"] for pair in case["pairs"])
        case_cells = [by_index[index] for pair in case["pairs"] for indices in pair["cells"].values()
            for index in indices if index in by_index]
        case["p99_reporting"] = {"minimum_commands_per_cell": 10000,
            "all_cells_meet_count_floor": case["valid"] and bool(case_cells)
                and all(cell.get("samples", 0) >= 10000 for cell in case_cells),
            "cells_below_floor": [cell.get("cell") for cell in case_cells if cell.get("samples", 0) < 10000],
            "scope": "counts do not change any A/A threshold and never prove stable tails"}
        if out["comparison"] == "A/A":
            metrics = {}
            for metric, (lower, upper) in AA_BOUNDS.items():
                median = case["all_rounds"][metric]["median"]
                metrics[metric] = {"median_peer_over_parent": median, "lower": lower, "upper": upper,
                    "passed": median is not None and lower <= median <= upper}
            case["aa_attribution_gate"] = {"passed": case["valid"] and all(item["passed"] for item in metrics.values()),
                "metrics": metrics, "scope": "case-wise medians; every pair retained, no A/A correction or automatic retry"}
        out["cases"].append(case)
    out["planned_cells"] = len(plan)
    out["observed_cells"] = len(out["cells"])
    out["valid"] = (not out["errors"] and bool(out["cases"])
                    and all(cell["valid"] for cell in out["cells"])
                    and all(case["valid"] for case in out["cases"]))
    if out["comparison"] == "A/A":
        for case in out["cases"]:
            gate = case["aa_attribution_gate"]
            gate.update(passed=out["valid"] and gate["passed"],
                        panel_valid=out["valid"], panel_errors=list(out["errors"]))
    return out


def format_value(value):
    return "unavailable" if value is None else f"{value:.6g}"


def markdown(summary):
    lines = ["# Lua paired experiment analysis", "", summary["interpretation"], "",
             "Ratios are **peer / parent**, one ratio per planned block. Higher throughput is favorable; "
             "lower latency/CPU/memory is favorable. Statistics have equal weight per block, not per command. "
             "A/A and A/B panels remain separate; no calibration subtraction is performed.", "",
             "P50/P99/max and CPU/op are recomputed from every exact histogram bin and raw process CPU clocks. "
             "Throughput is recomputed from samples / seconds. Memory is the driver's recorded observation, "
             "not an independent RSS/PSS resample. Cold latency is one command per process, not a cold P99. "
             "TCP mode remains caller-declared. The reply/reopen checks are driver reports, not replayed by this analyzer.", ""]
    for comparison in ("A/A", "A/B", "unknown"):
        panels = [panel for panel in summary["panels"] if panel["comparison"] == comparison]
        if not panels:
            continue
        lines += [f"## {comparison}", ""]
        for panel in panels:
            lines += [f"### {panel['directory']}", "",
                      f"Catalog state: **{panel['catalog_state']}**. Missing legacy state means as-is, not proof of a never-materialized catalog.", "",
                      f"Evidence checks: **{'valid' if panel['valid'] else 'INVALID / INCOMPLETE'}**; "
                      f"{panel['observed_cells']} observed / {panel['planned_cells']} planned cells.", ""]
            for error in panel["errors"]:
                lines.append(f"- {error}")
            for failure in panel["failures"]:
                lines.append(f"- Failure {failure['cell']}: {failure.get('record', failure.get('error'))}")
            for cell in panel["cells"]:
                if cell["errors"]:
                    lines.append(f"- Cell {cell.get('cell')} / JSONL line {cell['line']}: {'; '.join(cell['errors'])}")
            lines.append("")
            for case in panel["cases"]:
                lines += [f"#### {case['path']} / {case['mode']} / {case['workload']}", "",
                          "| Block | Throughput | P50 | P99 | CPU/op | Driver CPU/op | RSS after | PSS after | Cold command | Pair check |",
                          "|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|"]
                shown = ("commands_per_second", "p50_us", "p99_us", "cpu_ns_per_op", "driver_cpu_ns_per_op",
                         "rss_after_kib", "pss_after_kib", "cold_command_ns")
                for pair in case["pairs"]:
                    values = " | ".join(format_value(pair["ratios_peer_over_parent"][metric]) for metric in shown)
                    check = "; ".join(pair["errors"]) or "valid"
                    lines.append(f"| {pair['block']} | {values} | {check} |")
                lines += ["", "| Metric | Available / planned pairs | Geometric mean | Median | Min | Max |",
                          "|---|---:|---:|---:|---:|---:|"]
                for metric, stats in case["all_rounds"].items():
                    values = " | ".join(format_value(stats[key]) for key in ("geometric_mean", "median", "min", "max"))
                    lines.append(f"| {metric} | {stats['available_pairs']} / {stats['planned_pairs']} | {values} |")
                lines += ["", "All per-pair metrics and absolute recomputed cell values are in summary.json. "
                          "Unavailable clocks, zero denominators, or invalid/missing pairs produce no all-round statistic "
                          "for that metric; remaining blocks are not silently substituted.", ""]
    if summary.get("attribution_cases"):
        lines += ["## Predeclared attribution and sample-count reports", "",
            "A/A median bounds: throughput and CPU/op 0.95–1.05; P99 0.85–1.15. "
            "Every A/B case is retained even when its matching A/A gate fails. "
            "A 10,000-command floor is reported for every cell; it never relaxes the A/A gate "
            "and meeting it alone does not establish stable P99.", "",
            "| Catalog state | Path | Mode | Workload | A/A attribution | All A/B cells >= 10,000 samples |",
            "|---|---|---|---|---|---|"]
        for case in summary["attribution_cases"]:
            lines.append(f"| {case['catalog_state']} | {case['path']} | {case['mode']} | {case['workload']} | "
                f"{'passed' if case['aa_attribution_passed'] else 'diagnostic only'} | "
                f"{case['p99_reporting']['all_cells_meet_count_floor']} |")
        lines.append("")
    return "\n".join(lines) + "\n"


def matching_attribution(panels):
    calibrations = defaultdict(list)
    for panel in panels:
        if panel["comparison"] == "A/A":
            for case in panel["cases"]:
                calibrations[(case["catalog_state"], *tuple(case[key] for key in CASE_FIELDS))].append(case["aa_attribution_gate"])
    attribution = []
    for panel in panels:
        if panel["comparison"] != "A/B":
            continue
        for case in panel["cases"]:
            matches = calibrations.get((case["catalog_state"], *tuple(case[key] for key in CASE_FIELDS)), [])
            gate = matches[0] if len(matches) == 1 else None
            attribution.append({**{key: case[key] for key in CASE_FIELDS},
                "catalog_state": case["catalog_state"],
                "aa_attribution_passed": gate is not None and gate["passed"], "aa_gate": gate,
                "matching_aa_cases": len(matches), "p99_reporting": case["p99_reporting"],
                "meaning": "failed or missing A/A marks this A/B case diagnostic; never subtract A/A or delete adverse pairs"})
    return attribution


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("panels", nargs="+", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    paths = [path.resolve() for path in args.panels]
    if len(set(paths)) != len(paths):
        parser.error("each panel must be supplied only once")
    panels = [analyze_panel(path) for path in paths]
    attribution = matching_attribution(panels)
    summary = {
        "schema": "pr158.lua-paired-analysis.v1", "analyzed_at": datetime.now(timezone.utc).isoformat(),
        "analyzer_sha256": digest(__file__), "valid": all(panel["valid"] for panel in panels),
        "interpretation": "Descriptive evidence validation only; no source-causality, host-exclusivity, "
                          "feature-parity, significance or performance acceptance is inferred.",
        "methods": {"quantile": "nearest rank ceil(N * p / 100), all exact histogram counts",
                    "cpu": "raw after - before in nanoseconds, divided by acknowledged commands (not internal INCRs)",
                    "ratio": "peer / parent within one planned case and block",
                    "aggregation": "equal-weight paired ratios within each panel/case; no pooling across panels or A/A and A/B; catalog state is part of A/A matching",
                    "missing": "retain invalid/missing pairs; suppress all-round statistics if any ratio is unavailable",
                    "float_check": {"relative_tolerance": REL_TOL, "absolute_tolerance": ABS_TOL}},
        "attribution_cases": attribution,
        "all_aa_attribution_gates_passed": bool(attribution) and all(case["aa_attribution_passed"] for case in attribution),
        "panels": panels,
    }
    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "summary.json").write_text(json.dumps(summary, indent=2, allow_nan=False) + "\n")
    (args.output / "summary.md").write_text(markdown(summary))
    print(json.dumps({"valid": summary["valid"], "panels": len(panels), "output": str(args.output.resolve())}))
    return 0 if summary["valid"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
