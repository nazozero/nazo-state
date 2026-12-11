#!/usr/bin/env python3
"""Audit the frozen cache study without running products or discarding failures."""
import argparse
from collections import Counter
import hashlib
import json
import math
from pathlib import Path
import random
import statistics

from lua_evalsha_gate import response
from lua_research_analyze import histogram_quantiles, matches_number


PROTOCOL_SHA256 = "8214cb5551c39f599a509ff8abdbb11defad5a13ac0396c9b6cb8a5fe4b4db76"
CASE_FIELDS = ("path", "mode", "workload")
KINDS = {"set", "get", "script_load", "eval", "evalsha", "evalsha_miss",
         "exists_hit", "exists_miss", "flush", "command", "command_count"}
HISTORY = ("history_fill", "history_pin", "history_refill", "history_evict",
           "history_flush", "history_idle", "history_reseed")


def require(value, message):
    if not value:
        raise ValueError(message)


def integer(value, label, minimum=0):
    require(type(value) is int and value >= minimum, f"{label}: expected integer >= {minimum}")
    return value


def finite(value, label, minimum=0):
    require(type(value) in (int, float) and math.isfinite(value) and value >= minimum,
            f"{label}: expected finite number >= {minimum}")
    return value


def read_json(path):
    def pairs(items):
        out = {}
        for key, value in items:
            require(key not in out, "duplicate JSON key: " + key)
            out[key] = value
        return out

    def constant(value):
        raise ValueError("nonfinite JSON: " + value)

    return json.loads(Path(path).read_text(), object_pairs_hook=pairs, parse_constant=constant)


def canonical_sha(value):
    raw = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode()
    return hashlib.sha256(raw).hexdigest()


def load_protocol(path):
    p = read_json(path)
    require(canonical_sha(p) == PROTOCOL_SHA256, "frozen cache protocol differs")
    require(p["schema"] == "pr158.lua-script-cache-study.v1", "cache protocol schema differs")
    require(len(cases(p)) == p["case_count"] == 32, "cache case inventory differs")
    require(len(plan(p)) == p["cells_per_panel"] == p["expected_aa_cells"] == 384,
            "cache panel inventory differs")
    require(p["expected_measured_cells"] == 768, "cache AA/AB inventory differs")
    return p


def cases(p):
    result = [dict(path=path, mode="memory", workload=workload)
              for path in p["paths"] for workload in p["memory_workloads"]]
    result += [dict(path=path, mode=mode, workload=workload)
               for mode in ("write", "sync") for path in p["paths"]
               for workload in p["durable_workloads"]]
    return result


def plan(p):
    inventory = cases(p)
    rng = random.Random(p["seed"])
    result = []
    for block in range(p["blocks_per_panel"]):
        shuffled = inventory.copy()
        rng.shuffle(shuffled)
        for case in shuffled:
            roles = ("parent", "peer") if (block + inventory.index(case)) % 2 == 0 else ("peer", "parent")
            result.extend({**case, "block": block, "role": role} for role in roles)
    return [{"cell": index, **value} for index, value in enumerate(result)]


def phase_names(path, mode, workload):
    names = ["open", "setup"]
    if workload == "cache_get_catalog":
        names.append("catalog")
    elif workload == "cache_history":
        names.extend(HISTORY)
    elif workload not in ("cache_get", "cache_unique"):
        names.append("preload")
    names.extend(("cold", "warmup", "measure", "verify"))
    if path == "embedded":
        names.append("native_verify")
    names.append("close")
    if path == "embedded" and mode != "memory":
        names.extend(("reopen", "reopen_close"))
    return names


def step_counts(workload, start, count):
    if not count:
        return {}
    if workload in ("cache_get", "cache_get_catalog"):
        return {"get": count}
    if workload == "cache_unique":
        return {"eval": count}
    if workload != "cache_probe":
        return {"evalsha": count}
    # Count residue classes without executing requests or iterating over samples.
    kinds = ("evalsha", "exists_hit", "evalsha_miss", "eval", "exists_miss", "evalsha_miss")
    result = Counter()
    for residue, kind in enumerate(kinds):
        first = start + (residue - start) % 6
        amount = max(0, (start + count - 1 - first) // 6 + 1)
        if amount:
            result[kind] += amount
    return dict(result)


def expected_kinds(name, workload, measured, p):
    if name in ("open", "native_verify", "close", "reopen_close", "history_idle"):
        return {}
    if name == "setup":
        return {"set": 1}
    if name == "catalog":
        return {"command": 1, "command_count": 1}
    if name == "preload":
        if workload.startswith("cache_pinned"):
            return {"script_load": p["workload_contracts"][workload]["pin_count"]}
        if workload == "cache_mixed":
            return {"script_load": 128, "eval": 500}
        return {"eval": 500}
    if name in ("history_fill", "history_refill", "history_evict"):
        return {"eval": 500}
    if name == "history_pin":
        return {"script_load": 500}
    if name == "history_flush":
        return {"flush": 1, "exists_miss": 1}
    if name == "history_reseed":
        return {"eval": 1}
    if name in ("verify", "reopen"):
        return {"get": 1}
    if name == "cold":
        return step_counts(workload, 0, 1)
    if name == "warmup":
        return step_counts(workload, 1, p["warmup_samples"])
    if name == "measure":
        return step_counts(workload, 1 + p["warmup_samples"], measured)
    raise ValueError("unknown phase: " + name)


def memory(value, path):
    require(set(value) == {"driver", "server"}, "process memory ownership differs")
    for owner in ("driver", "server"):
        if owner == "server" and path == "embedded":
            require(value[owner] is None, "embedded process memory counted twice")
            continue
        require(set(value[owner]) == {"rss_kib", "pss_kib", "threads"}, "memory field inventory differs")
        for field in ("rss_kib", "pss_kib", "threads"):
            integer(value[owner][field], owner + " memory " + field, 1)
        require(value[owner]["pss_kib"] <= value[owner]["rss_kib"], "PSS exceeds RSS")


def cpu(value, path):
    before = integer(value["driver_before_ns"], "driver CPU before")
    after = integer(value["driver_after_ns"], "driver CPU after", before)
    driver = integer(value["driver_ns"], "driver CPU delta")
    require(driver == after - before, "driver CPU differs from raw clocks")
    if path == "embedded":
        require(all(value[key] is None for key in ("server_before_ns", "server_after_ns", "server_ns")),
                "embedded process CPU counted twice")
        server = 0
    else:
        before = integer(value["server_before_ns"], "server CPU before")
        after = integer(value["server_after_ns"], "server CPU after", before)
        server = integer(value["server_ns"], "server CPU delta")
        require(server == after - before, "server CPU differs from raw clocks")
    require(integer(value["total_ns"], "total CPU") == driver + server, "unique-process CPU sum differs")
    return {"driver": driver, "server": server, "total": driver + server,
            "target": driver if path == "embedded" else server}


def phase(value, path, floor):
    elapsed = integer(value["wall_ns"], "phase wall")
    commands = integer(value["commands"], "phase commands")
    lua = integer(value["successful_lua_commands"], "successful Lua commands")
    require(isinstance(value["kinds"], dict), "missing per-kind evidence")
    require(set(value["kinds"]) <= KINDS, "unknown command kind")
    combined = Counter()
    inventory = {}
    summaries = {}
    for kind, item in value["kinds"].items():
        samples = integer(item["samples"], kind + " samples", 1)
        require(type(item["checked_replies"]) is int and item["checked_replies"] == samples,
                "unchecked command replies: " + kind)
        quantiles = histogram_quantiles(item["histogram_ns"], samples)
        for ns, count in item["histogram_ns"]:
            combined[ns] += count
        inventory[kind] = samples
        summaries[kind] = {"samples": samples, "checked_replies": samples,
                           "p50_us": quantiles[0] / 1000, "p99_us": quantiles[1] / 1000,
                           "max_us": quantiles[2] / 1000,
                           "p99_sample_count_gate": samples >= floor,
                           "p99_scope": "reporting floor met" if samples >= floor else "descriptive only"}
    require(sum(inventory.values()) == commands, "phase command/histogram count differs")
    require(lua == inventory.get("eval", 0) + inventory.get("evalsha", 0),
            "Lua-success denominator includes another command kind")
    histogram = [[ns, count] for ns, count in sorted(combined.items())]
    latency_sum = sum(ns * count for ns, count in histogram)
    require(latency_sum <= elapsed, "serialized command latency exceeds phase wall")
    quantiles = histogram_quantiles(histogram, commands) if commands else (None, None, None)
    process_cpu = cpu(value["cpu"], path)
    for field in ("memory_before", "memory_after"):
        memory(value[field], path)
    integer(value["retained_samples_bytes"], "retained sample bytes")
    return {"commands": commands, "successful_lua_commands": lua, "kinds": summaries,
            "inventory": inventory, "wall_ns": elapsed, "cpu": process_cpu,
            "latency_sum_ns": latency_sum,
            "p50_us": None if not commands else quantiles[0] / 1000,
            "p99_us": None if not commands else quantiles[1] / 1000,
            "max_us": None if not commands else quantiles[2] / 1000,
            "p99_sample_count_gate": commands >= floor}


def validate_server(server):
    require(server["normal_shutdown"] is True and server["exit_code"] == 0
            and server["status"] == "closed" and server["shutdown_eof"] is True
            and server["shutdown_reply_hex"] == "" and not server.get("forced_kill", False),
            "server did not close normally")
    require(server["exit_before_shutdown"] is None and "shutdown_error" not in server,
            "server exited before normal shutdown")
    integer(server["pid"], "server PID", 1)
    times = [integer(server[key], key) for key in
             ("before_spawn_ns", "after_spawn_ns", "ready_ns", "before_shutdown_ns", "closed_ns")]
    require(times == sorted(times), "server lifecycle chronology differs")
    require(server["spawn_to_public_ready_ns"] == times[2] - times[0]
            and server["shutdown_ns"] == times[4] - times[3], "server durations differ")
    require(response(bytes.fromhex(server["ping_reply_hex"])) == ("simple", b"PONG"),
            "server public readiness reply differs")
    return {"spawn_to_public_ready_ns": server["spawn_to_public_ready_ns"],
            "shutdown_ns": server["shutdown_ns"]}


def validate_result(row, p):
    r = row["result"]
    require(row["status"] == "ok", "partial/failed outer lifecycle")
    require(r["schema"] == "pr158.lua-cache-bench.v1" and r["status"] == "ok",
            "partial/failed driver evidence")
    require(all(r[key] == row[key] for key in CASE_FIELDS), "driver case differs")
    path, mode, workload = (row[key] for key in CASE_FIELDS)
    require(dict(zip(CASE_FIELDS, (path, mode, workload))) in cases(p), "undeclared case")
    require(r["protocol"] == "RESP2" and r["requested_seconds"] == p["seconds_per_cell"]
            and r["requested_min_commands"] == p["min_samples_per_cell"]
            and r["warmup_commands"] == p["warmup_samples"] and r["cold_commands"] == 1
            and r["seed"] == p["seed"] and r["all_replies_verified"] is True,
            "driver settings or reply verification differs")
    integer(r["pids"]["driver"], "driver PID", 1)
    if path == "embedded":
        require(r["pids"]["server"] is None and row["server"] is None and row["reopen"] is None,
                "embedded evidence has a second process")
    else:
        require(r["pids"]["server"] == row["server"]["pid"]
                and r["pids"]["server"] != r["pids"]["driver"], "TCP PID attribution differs")
    require(r["connection_info_commands"] == (1 if path == "tcp" else 0), "connection INFO accounting differs")
    require(r["catalog_verified"] is (workload == "cache_get_catalog"), "catalog priming differs")
    require([value["name"] for value in r["phases"]] == phase_names(path, mode, workload),
            "missing/reordered/duplicated phase")
    measured_raw = next(value for value in r["phases"] if value["name"] == "measure")
    measured_count = integer(measured_raw["commands"], "measured public commands", p["min_samples_per_cell"])
    require(measured_raw["wall_ns"] >= p["seconds_per_cell"] * 1_000_000_000,
            "measured window shorter than frozen duration")
    summaries = {}
    for value in r["phases"]:
        name = value["name"]
        summary = phase(value, path, p["p99_min_samples_reporting_floor"])
        require(summary["inventory"] == expected_kinds(name, workload, measured_count, p),
                "phase trace/kind count differs: " + name)
        if name == "history_idle":
            require(summary["wall_ns"] >= 500_000_000, "history retention observation shortened")
        summaries[name] = summary
    life = r["lifecycle"]
    total_wall = integer(life["wall_ns"], "driver lifecycle wall")
    life_cpu = cpu(life["cpu"], path)
    for field in ("memory_before", "memory_after"):
        memory(life[field], path)
    require(total_wall >= sum(item["wall_ns"] for item in summaries.values()),
            "lifecycle omits phase wall cost")
    for owner in (("driver", "server") if path == "tcp" else ("driver",)):
        require(life_cpu[owner] >= sum(item["cpu"][owner] for item in summaries.values()),
                "lifecycle omits phase CPU cost")
        previous = life["cpu"][owner + "_before_ns"]
        for value in r["phases"]:
            require(previous <= value["cpu"][owner + "_before_ns"], "phase CPU clocks overlap or run backwards")
            previous = value["cpu"][owner + "_after_ns"]
        require(previous <= life["cpu"][owner + "_after_ns"], "lifecycle ends before final phase")
    lua = sum(item["successful_lua_commands"] for item in summaries.values())
    is_get = workload in ("cache_get", "cache_get_catalog")
    expected = None if is_get else lua
    require(r["expected_counter"] == expected and r["final_nonce"] == expected,
            "terminal counter/nonce differs from all successful Lua acknowledgements")
    require(r["final_value"] == (p["ordinary_value"] if is_get else str(lua)),
            "final public value differs")
    require(r["native_final_value_verified"] is (path == "embedded"), "native final state verification differs")
    require(r["reopen_verified"] is (path == "embedded" and mode != "memory"), "embedded normal reopen evidence differs")
    measured = summaries["measure"]
    wall = measured["wall_ns"]
    measured_lua = measured["successful_lua_commands"]
    metrics = {"commands_per_second": measured_count * 1e9 / wall,
               "successful_lua_per_second": measured_lua * 1e9 / wall,
               "cpu_ns_per_public_command": measured["cpu"]["total"] / measured_count,
               "target_cpu_ns_per_public_command": measured["cpu"]["target"] / measured_count,
               "driver_cpu_ns_per_public_command": measured["cpu"]["driver"] / measured_count,
               "all_public_work_cpu_ns_per_successful_lua": None if not measured_lua else measured["cpu"]["total"] / measured_lua,
               "p50_us": measured["p50_us"], "p99_us": measured["p99_us"], "max_us": measured["max_us"],
               "driver_lifecycle.wall_ns": total_wall, "driver_lifecycle.cpu_ns": life_cpu["total"],
               "driver_lifecycle.public_commands": sum(item["commands"] for item in summaries.values()) + r["connection_info_commands"]}
    for value in r["phases"]:
        name = value["name"]
        metrics[name + ".wall_ns"] = value["wall_ns"]
        for owner in ("driver", "server", "total", "target"):
            metrics[name + "." + owner + "_cpu_ns"] = summaries[name]["cpu"][owner]
        metrics[name + ".retained_samples_bytes"] = value["retained_samples_bytes"]
        for stage in ("memory_before", "memory_after"):
            for owner, fields in value[stage].items():
                if fields is not None:
                    for field, amount in fields.items():
                        metrics[f"{name}.{stage}.{owner}.{field}"] = amount
    if path == "tcp":
        metrics.update({"server." + key: value for key, value in validate_server(row["server"]).items()})
        if mode != "memory":
            reopened = row["reopen"]
            require(reopened["verified"] is True, "TCP normal reopen verification absent")
            observed = reopened["result"]
            require(observed["schema"] == "pr158.lua-cache-reopen.v1" and observed["status"] == "ok"
                    and observed["path"] == path and observed["mode"] == mode
                    and observed["expected_counter"] == lua and observed["observed_counter"] == lua
                    and observed["public_get_verified"] is True,
                    "TCP reopen driver evidence differs")
            require(reopened["reply_hex"] == observed["reply_hex"], "raw reopened reply was substituted")
            require(response(bytes.fromhex(reopened["reply_hex"])) == r["final_value"].encode(),
                    "TCP raw reopened value differs")
            metrics.update({"reopen_server." + key: value for key, value in validate_server(reopened["server"]).items()})
        else:
            require(row["reopen"] is None, "fresh TCP Memory falsely claims persistence")
    outer = row["cell_lifecycle"]
    require(integer(outer["wall_ns"], "outer cell wall") >= total_wall, "outer lifecycle omits driver work")
    require(outer["wall_ns"] <= p["case_timeout_seconds"] * 1_000_000_000,
            "complete cell exceeded its prospective deadline")
    if path == "tcp":
        servers = [row["server"]] + ([row["reopen"]["server"]] if mode != "memory" else [])
        require(row["server"]["closed_ns"] - row["server"]["before_spawn_ns"] >= total_wall,
                "server lifetime does not contain the driver lifecycle")
        if mode != "memory":
            require(row["server"]["closed_ns"] <= row["reopen"]["server"]["before_spawn_ns"],
                    "reopen began before the original server closed")
        require(sum(server["closed_ns"] - server["before_spawn_ns"] for server in servers) <= outer["wall_ns"],
                "outer lifecycle omits server/reopen wall cost")
    parent_before = integer(outer["parent_cpu_before_ns"], "runner CPU before")
    parent_after = integer(outer["parent_cpu_after_ns"], "runner CPU after", parent_before)
    child_delta = 0
    for field in ("user_seconds", "system_seconds"):
        before = finite(outer["children_cpu_before"][field], "children CPU before")
        after = finite(outer["children_cpu_after"][field], "children CPU after", before)
        child_delta += after - before
    require(child_delta * 1e9 + 1_000_000 >= life_cpu["total"],
            "complete-cell child CPU omits measured process CPU (1ms rusage rounding allowance)")
    # RUSAGE_CHILDREN already includes the waited driver and server. Never add
    # their internal CPU measurements to this complete-cell accounting again.
    metrics.update({"complete_cell.wall_ns": outer["wall_ns"],
                    "complete_cell.children_cpu_ns": child_delta * 1e9,
                    "complete_cell.runner_cpu_ns": parent_after - parent_before,
                    "complete_cell.cpu_ns": child_delta * 1e9 + parent_after - parent_before})
    require(metrics["cpu_ns_per_public_command"] > 0 and metrics["target_cpu_ns_per_public_command"] > 0,
            "measured CPU is unobserved")
    return {"metrics": metrics, "phases": summaries,
            "measured_public_commands": measured_count, "measured_successful_lua_commands": measured_lua,
            "terminal_counter": expected,
            "cpu_scope": "All measured public-command work; division by successful Lua count is amortized mixed-work cost, not isolated Lua CPU."}


def ratio(peer, parent):
    if peer is None or parent is None or parent == 0:
        return None
    return peer / parent


def paired(rows, values, p, comparison, inventory=None):
    inventory = cases(p) if inventory is None else inventory
    groups = {}
    duplicates = set()
    for row, value in zip(rows, values):
        key = (tuple(row.get(field) for field in CASE_FIELDS), row.get("block"), row.get("role"))
        if key in groups:
            duplicates.add(key)
        groups[key] = value
    result = []
    for case in inventory:
        identity = tuple(case[field] for field in CASE_FIELDS)
        pairs = []
        for block in range(p["blocks_per_panel"]):
            pair = {"block": block, "complete": True}
            for role in ("parent", "peer"):
                key = (identity, block, role)
                value = groups.get(key)
                pair[role] = None if value is None else value["metrics"]
                if value is None or key in duplicates:
                    pair["complete"] = False
            if pair["complete"]:
                require(pair["parent"].keys() == pair["peer"].keys(), "paired metric inventory differs")
                pair["ratios"] = {key: ratio(pair["peer"][key], value) for key, value in pair["parent"].items()}
            else:
                pair["ratios"] = None
            pairs.append(pair)
        complete = all(pair["complete"] for pair in pairs)
        medians = {}
        if complete:
            for key in pairs[0]["ratios"]:
                observations = [pair["ratios"][key] for pair in pairs]
                medians[key] = statistics.median(observations) if all(value is not None for value in observations) else None
        gate = {}
        if comparison == "AA":
            for key, (lower, upper) in p["aa_bounds_peer_over_parent"].items():
                value = medians.get(key)
                gate[key] = {"median_peer_over_parent": value, "lower": lower, "upper": upper,
                             "passed": complete and value is not None and math.isfinite(value) and lower <= value <= upper}
        result.append({"case": case, "complete": complete, "pairs": pairs,
                       "median_peer_over_parent": medians, "aa_metrics": gate,
                       "aa_passed": all(value["passed"] for value in gate.values()) if gate else None})
    return result


def identities(meta, p):
    require(set(meta["identities"]) == {"parent", "peer"}, "role identities incomplete")
    for role, identity in meta["identities"].items():
        reference = "parent" if role == "parent" or meta["comparison"] == "AA" else "candidate"
        require(identity["commit"] == p[reference + "_commit"]
                and identity["tree"] == p[reference + "_tree"], "immutable runtime tree differs")
        require(identity["features_requested"] == p["explicit_features"]
                and identity["profile_environment"] == p["profile"], "runtime build declaration differs")
        require(identity["common_driver_sources"], "child driver source proof absent")
        require(any(path.endswith("lua_path_bench.rs") for path in identity["common_driver_sources"])
                and any(path.endswith("cache.rs") for path in identity["common_driver_sources"]),
                "parent/child driver source proof incomplete")
        require(identity["sources_unchanged"] is True, "runtime sources changed after build")
        actual = identity["full_feature_verification"]
        require(set(actual) == set(p["required_actual_features"]), "actual runtime feature inventory differs")
        for package, features in p["required_actual_features"].items():
            require(sorted(actual[package]["features"]) == sorted(features)
                    and str(actual[package]["profile"]["opt_level"]) == "3", "actual runtime capability/profile differs")
        gate = identity["cache_oracles"]
        require(gate["runtime_libraries_match_measured_product"] is True
                and gate["runtime_features_profiles"] == actual,
                "common oracle did not use the measured product runtime")
        # After the gate, CI renames the target directory and adds retained_path
        # to the build identity. Compare the original actual artifact identity;
        # a later retention locator is not a different runtime input.
        require(set(gate["runtime_libraries"]) == set(identity["runtime_libraries"])
                == set(p["required_actual_features"]), "oracle runtime library inventory differs")
        for package, library in gate["runtime_libraries"].items():
            require(all(library[field] == identity["runtime_libraries"][package][field]
                        for field in ("path", "sha256", "bytes")),
                    "common oracle runtime bytes or actual link input differ")
        executed = gate["executed"]
        require(len(executed) == len(p["common_oracles"])
                and {item["target"] for item in executed} == set(p["common_oracles"]),
                "both exact common oracle targets must execute")
        for item in executed:
            require(item["name"] == p["common_oracles"][item["target"]]
                    and item["passed"] is True and item["listed"].count(item["name"]) == 1,
                    "exact public oracle absent, changed or not passed")
            require(str(item["artifact"]["profile"]["opt_level"]) == "3"
                    and sorted(item["artifact"]["features"])
                    == sorted(p["required_actual_features"]["nazo-state-server"]),
                    "oracle artifact features/profile differs")
            require(bool(item["codegen"]), "oracle actual rustc codegen evidence absent")
            for field in ("sha256", "stdout_sha256"):
                require(isinstance(item[field], str) and len(item[field]) == 64
                        and all(char in "0123456789abcdef" for char in item[field]),
                        "oracle fingerprint invalid")
    parent, peer = (meta["identities"][name] for name in ("parent", "peer"))
    require(parent["common_driver_sources"] == peer["common_driver_sources"], "common driver source bytes differ")
    if meta["comparison"] == "AA":
        require(parent["executables"].keys() == peer["executables"].keys(), "A/A executable inventory differs")
        require(all(parent["executables"][key]["sha256"] == peer["executables"][key]["sha256"]
                    for key in parent["executables"]), "A/A does not use the same ELF files")


def audit(folder, p):
    folder = Path(folder)
    meta = read_json(folder / "metadata.json")
    require(meta["schema"] == "pr158.lua-cache-panel.v1" and meta["protocol"] == p
            and meta["comparison"] in ("AA", "AB"), "panel protocol differs")
    identities(meta, p)
    expected = plan(p)
    errors = []
    started = integer(meta["started_ns"], "panel start")
    declared = read_json(folder / "plan.json")
    if declared != expected:
        errors.append("frozen plan/order differs")
    rows, values, observations = [], [], []
    source = folder / "runs.jsonl"
    if source.exists():
        with source.open() as stream:
            for index, line in enumerate(stream):
                try:
                    row = json.loads(line)
                    require(index < len(expected) and row["cell"] == index
                            and all(row[key] == value for key, value in expected[index].items()),
                            "chronological row identity/order differs")
                    value = validate_result(row, p)
                    # Preserve all raw histograms in runs.jsonl. Pairing needs
                    # only identity plus audited summaries, not another copy
                    # of every bin from every completed observation.
                    rows.append({key: row[key] for key in ("cell", "block", "role", *CASE_FIELDS)})
                    values.append(value)
                    observations.append({"cell": index, **expected[index], "valid": True,
                                         "phase_summary": value["phases"],
                                         "measured_public_commands": value["measured_public_commands"],
                                         "measured_successful_lua_commands": value["measured_successful_lua_commands"]})
                except (ValueError, KeyError, TypeError, OverflowError, StopIteration) as error:
                    errors.append(f"cell {index}: {error}")
                    if index < len(expected):
                        rows.append({"cell": index, **expected[index]})
                        values.append(None)
                    observations.append({"cell": index, "valid": False, "error": repr(error)})
    if len(observations) != len(expected):
        errors.append(f"expected {len(expected)} rows, observed {len(observations)}")
    try:
        complete = read_json(folder / "complete.json")
        require(complete["status"] == "complete" and complete["cells"] == len(expected), "panel completion receipt differs")
        finished = integer(complete["finished_ns"], "panel finish", started)
    except (OSError, ValueError, KeyError, TypeError) as error:
        finished = None
        errors.append("completion receipt: " + repr(error))
    summaries = paired(rows, values, p, meta["comparison"])
    failed = [value["case"] for value in summaries if value["aa_passed"] is False]
    valid = not errors and all(value["complete"] for value in summaries)
    return {"schema": "pr158.lua-cache-analysis.v1", "directory": str(folder), "comparison": meta["comparison"],
            "valid": valid, "errors": errors, "expected_rows": len(expected), "observed_rows": len(observations),
            "started_ns": started, "finished_ns": finished,
            "binary_sha256": {role: {name: item["sha256"] for name, item in identity["executables"].items()}
                              for role, identity in meta["identities"].items()},
            "cases": summaries, "observations": observations,
            "aa_gate": {"ab_allowed": valid and not failed, "failed_cases": failed,
                        "policy": "All 32 six-pair median gates, same ELF, no retries or subtraction."}
                       if meta["comparison"] == "AA" else None,
            "methods": {"quantile": "nearest rank ceil(N*p/100) over every exact integer-ns frequency",
                        "pair_summary": "median of all six within-block ratios; every adverse pair retained",
                        "scope": "All phase and complete-cell costs retained; no automatic Pareto adoption claim."}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--protocol", type=Path, required=True)
    parser.add_argument("--input", type=Path, action="append", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    output = {"valid": False, "errors": [], "panels": []}
    try:
        protocol = load_protocol(args.protocol)
        for folder in args.input:
            output["panels"].append(audit(folder, protocol))
        require(all(panel["valid"] for panel in output["panels"]), "one or more panels incomplete/invalid")
        if len(output["panels"]) == 1:
            output.update(output["panels"][0])
        else:
            require([panel["comparison"] for panel in output["panels"]] == ["AA", "AB"], "panels must be AA then AB")
            require(output["panels"][0]["aa_gate"]["ab_allowed"], "AB exists despite failed AA")
            require(output["panels"][0]["finished_ns"] <= output["panels"][1]["started_ns"],
                    "AB began before all AA observations completed")
            require(output["panels"][0]["binary_sha256"]["parent"]
                    == output["panels"][1]["binary_sha256"]["parent"], "parent ELF changed between AA and AB")
        output["valid"] = True
    except (OSError, ValueError, KeyError, TypeError, OverflowError) as error:
        output["valid"] = False
        output["errors"].append(repr(error))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(output, indent=2, sort_keys=True, allow_nan=False) + "\n")
    return 0 if output["valid"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
