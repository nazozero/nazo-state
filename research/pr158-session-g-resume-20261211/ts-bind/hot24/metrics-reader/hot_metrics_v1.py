#!/usr/bin/env python3
"""Independent arithmetic reader for the frozen G hot24 experiment.

Only stdlib is imported. Producer metrics/comparison/valid_observation are never
inputs to arithmetic. The caller supplies an Evidence reader for one original
artifact and independently verified functional/source gates, when available.
No product is launched, no ELF body is read, and this module never adopts a result.
"""
from __future__ import annotations

import hashlib
import json
import math
from pathlib import Path, PurePosixPath
import statistics
from typing import Any

BASE = "7b434a55b2d6718453ed5857234efed7c9eda8cb"
CANDIDATE = "0a457b40439fd92f8b18e8275fc6d7bb06031ebc"
MEASUREMENT = "29da91b047ee113be2d4ee661a7c3764e0109b0e47e32caad89763311217f35e"
CONTRACT_SHA256S = frozenset(('f4295bb1dfc0665bbbe9d33c5c9f2d68fddea5fe34b09ebda70010aa5d7265c6',))
CONTRACT_CANONICAL_SHA256S = frozenset(('e2dd79b29a61b2c98af3d7a9065a992ccca0b5e0cbd20150d3534e5e7e25b3e3',))
U64_MAX = (1 << 64) - 1
ROLES = {"commands": ("embedded",), "tcp": ("service", "client"),
         "tcp-two-nodes": ("coordinator", "peer", "client")}
PAIR_ORDER = (("candidate", "control"), ("control", "candidate"),
              ("control", "candidate"), ("candidate", "control"),
              ("candidate", "control"), ("control", "candidate"))


def strict_json(raw: bytes):
    def pairs(items):
        out = {}
        for key, value in items:
            if key in out:
                raise ValueError("duplicate JSON key: " + key)
            out[key] = value
        return out
    def constant(value):
        raise ValueError("nonfinite JSON constant: " + value)
    return json.loads(raw, object_pairs_hook=pairs, parse_constant=constant)


class DirectoryEvidence:
    """Synthetic/local adapter; external ZIP readers can implement the same API."""
    def __init__(self, root):
        self.root = Path(root).resolve()
        self.names = tuple(sorted(str(p.relative_to(self.root)) for p in self.root.rglob("*") if p.is_file()))
        self._cache = {}

    def read(self, name):
        parts = PurePosixPath(name)
        if parts.is_absolute() or ".." in parts.parts or "\\" in name:
            raise ValueError("unsafe member")
        path = self.root.joinpath(*parts.parts)
        if not path.resolve().is_relative_to(self.root) or path.is_symlink():
            raise ValueError("escaped/symlink member")
        if name not in self._cache:
            self._cache[name] = path.read_bytes()
        return self._cache[name]

    def json(self, name):
        return strict_json(self.read(name))

    def body(self, name):
        raw = self.read(name)
        return {"sha256": hashlib.sha256(raw).hexdigest(), "bytes": len(raw)}


class Invalid(ValueError):
    pass


class Checks:
    def __init__(self):
        self.count = 0
        self.errors = []

    def need(self, condition, label):
        self.count += 1
        if not condition:
            raise Invalid(label)

    def error(self, path, error):
        self.errors.append({"path": path, "error": str(error)})


def integer(value, minimum=0, maximum=U64_MAX):
    return type(value) is int and minimum <= value <= maximum


def finite(value, *, positive=False):
    return type(value) in (int, float) and math.isfinite(value) and (value > 0 if positive else value >= 0)


def same_number(a, b, *, abs_tol=0.0):
    return type(a) in (int, float) and type(b) in (int, float) and math.isfinite(a) and math.isfinite(b) and math.isclose(a, b, rel_tol=1e-12, abs_tol=abs_tol)


def names_of(evidence):
    values = evidence.names() if callable(evidence.names) else evidence.names
    names = list(values)
    if len(names) != len(set(names)):
        raise Invalid("duplicate evidence member names")
    for name in names:
        path = PurePosixPath(name)
        if not isinstance(name, str) or path.is_absolute() or ".." in path.parts or "\\" in name:
            raise Invalid("unsafe evidence member name")
    return set(name for name in names if not name.endswith("/"))


def frozen_measurement(contract):
    if isinstance(contract, (str, Path)):
        raw = Path(contract).read_bytes()
        if hashlib.sha256(raw).hexdigest() not in CONTRACT_SHA256S:
            raise Invalid("wrong frozen contract bytes")
        contract = strict_json(raw)
    canonical = json.dumps(contract, sort_keys=True, separators=(",", ":")).encode()
    if hashlib.sha256(canonical).hexdigest() not in CONTRACT_CANONICAL_SHA256S:
        raise Invalid("unreviewed full contract content")
    encoded = json.dumps(contract["measurement"], sort_keys=True, separators=(",", ":")).encode()
    if hashlib.sha256(encoded).hexdigest() != MEASUREMENT or contract["measurement_sha256"] != MEASUREMENT:
        raise Invalid("wrong frozen measurement")
    if contract["products"]["baseline"]["sha"] != BASE or contract["products"]["candidate"]["sha"] != CANDIDATE:
        raise Invalid("wrong exact product pair")
    plan = contract["measurement"]
    if len(plan["cells_in_order"]) != 24 or tuple(map(tuple, plan["pair_order"])) != PAIR_ORDER:
        raise Invalid("wrong 24-cell/six-pair roster")
    return plan


def read_json(evidence, path):
    # Own duplicate/nonfinite parser, independent of the producer and outer parser.
    return strict_json(evidence.read(path))


def histogram(raw, count, checks):
    rows = []
    minimum_sample_total_ns = 0
    for line in raw.decode("ascii").splitlines():
        words = line.split()
        checks.need(len(words) == 2 and all(w.isdecimal() for w in words), "malformed histogram line")
        upper, amount = map(int, words)
        checks.need(integer(upper) and integer(amount, 1), "histogram integer outside u64")
        checks.need(not rows or upper > rows[-1][0], "histogram not strictly increasing")
        # For the immutable logarithmic histograms, each published upper bound
        # is the inclusive upper of its own source bucket (2048 exact bins).
        shift = max(0, upper.bit_length() - 11)
        checks.need(upper < 2048 or upper & ((1 << shift) - 1) == (1 << shift) - 1,
                    "histogram upper is not a source bucket boundary")
        # Every timed batch/query lies inside the whole driver timer. Use the
        # inclusive bucket's minimum, not its upper or an invented point estimate.
        lower = upper - ((1 << shift) - 1)
        minimum_sample_total_ns += lower * amount
        rows.append((upper, amount))
    checks.need(bool(rows) and sum(n for _, n in rows) == count, "histogram denominator mismatch")
    out = {"count": count, "occupied_bins": len(rows), "first_upper_ns": rows[0][0], "last_upper_ns": rows[-1][0],
           "minimum_sample_total_ns": minimum_sample_total_ns}
    for percentile in (50, 99):
        rank = (count * percentile + 99) // 100
        cumulative = 0
        for upper, amount in rows:
            cumulative += amount
            if cumulative >= rank:
                out[f"p{percentile}_us"] = upper / 1000.0
                out[f"p{percentile}_rank"] = rank
                break
    return out


def check_histogram_elapsed(hist, seconds, checks):
    # One nanosecond is solely a floating-point boundary allowance, not an
    # observation-duration limit. The final batch may legitimately cross MAX_MS.
    checks.need(hist["minimum_sample_total_ns"] <= seconds * 1_000_000_000 + 1,
                "histogram minimum sample total exceeds whole driver elapsed time")


def phase_sample(value, roles, checks, *, expected_pids=None):
    checks.need(isinstance(value, dict) and isinstance(value.get("processes"), dict), "missing process phase")
    checks.need(set(value["processes"]) == set(roles), "wrong process role set")
    begin, end = value.get("sample_begin_ns"), value.get("sample_end_ns")
    checks.need(integer(begin) and integer(end) and begin <= end, "invalid phase interval")
    previous = begin
    out = {}
    for role, row in sorted(value["processes"].items(), key=lambda item: item[1].get("sample_begin_ns", -1)):
        pid = row.get("pid")
        a, b = row.get("sample_begin_ns"), row.get("sample_end_ns")
        checks.need(integer(pid, 1) and integer(a) and integer(b) and previous <= a <= b <= end,
                    "invalid PID or sequential sampling interval")
        if expected_pids is not None:
            checks.need(pid == expected_pids[role], "PID changed between process phases")
        for key in ("cpu_ns", "rss_kib", "pss_kib", "peak_rss_kib"):
            checks.need(integer(row.get(key)), "missing/noninteger process counter: " + key)
        checks.need(row["peak_rss_kib"] >= row["rss_kib"], "VmHWM smaller than same status VmRSS")
        executable = row.get("executable", {})
        checks.need(executable.get("pid") == pid, "proc executable PID differs from sample")
        checks.need(isinstance(executable.get("prehashed_sha256"), str) and len(executable["prehashed_sha256"]) == 64,
                    "missing sampled executable identity")
        out[role] = {k: row[k] for k in ("pid", "cpu_ns", "rss_kib", "pss_kib", "peak_rss_kib", "sample_begin_ns", "sample_end_ns")}
        out[role]["executable"] = executable
        previous = b
    checks.need(len({r["pid"] for r in out.values()}) == len(roles), "one PID counted under multiple roles")
    return {"sample_begin_ns": begin, "sample_end_ns": end, "processes": out}


def derive_metrics(surface, before, after, commands, seconds, p99, checks):
    roles = ROLES[surface]
    checks.need(integer(commands, 1) and finite(seconds, positive=True) and finite(p99), "invalid metric denominator")
    pids = {role: before["processes"][role]["pid"] for role in roles}
    cpu = {}
    for role in roles:
        a, b = before["processes"][role], after["processes"][role]
        checks.need(a["pid"] == b["pid"] == pids[role], "PID changed in measured interval")
        checks.need(a["executable"] == b["executable"], "sampled executable identity changed in measured interval")
        checks.need(b["cpu_ns"] >= a["cpu_ns"], "negative CPU interval")
        cpu[role] = b["cpu_ns"] - a["cpu_ns"]
    result = {"p99_us": p99}
    result["requests_per_second" if surface == "tcp-two-nodes" else "commands_per_second"] = commands / seconds
    if surface == "commands":
        process = after["processes"]["embedded"]
        result.update(cpu_ns_per_command=cpu["embedded"] / commands,
                      rss_kib=process["rss_kib"], pss_kib=process["pss_kib"])
    else:
        suffix = "command" if surface == "tcp" else "op"
        services = ("service",) if surface == "tcp" else ("coordinator", "peer")
        for role in roles:
            result[f"{role}_cpu_ns_per_{suffix}"] = cpu[role] / commands
            for unit in ("rss_kib", "pss_kib"):
                result[f"{role}_{unit}"] = after["processes"][role][unit]
        result[f"service_cpu_ns_per_{suffix}"] = sum(cpu[role] for role in services) / commands
        result[f"total_cpu_ns_per_{suffix}"] = sum(cpu.values()) / commands
        for unit in ("rss_kib", "pss_kib"):
            result[f"service_{unit}"] = sum(after["processes"][role][unit] for role in services)
            result[f"total_{unit}"] = sum(after["processes"][role][unit] for role in roles)
    return result, cpu


def expected_maximum(cell, plan):
    if cell["surface"] == "tcp-two-nodes":
        return plan["maximum_samples"]["network_query_driver"]
    maximum = plan["maximum_samples"]["shared_kv_driver"]
    bounds = plan["persistence"]["kv_bounds"][cell["workload"]]
    if cell["mode"] != "memory" and bounds["per_batch"]:
        budget = plan["persistence"]["wal_budget_mib"] * 1024 * 1024
        maximum = min(maximum, (budget - bounds["setup"] - plan["warmup"]["shared_kv_driver_batches"] * bounds["per_batch"]) // bounds["per_batch"])
    return maximum


def check_launch(command, completion, raw, cell, phase, plan, checks):
    for key in ("argv", "cwd", "affinity_cpus", "binary", "environment", "started_at", "launch_ns", "timeout_seconds"):
        checks.need(command.get(key) == completion.get(key), "measurement command/completion changed: " + key)
    checks.need(completion.get("exit_code") == 0 and type(completion.get("exit_code")) is int,
                "driver did not finish successfully")
    checks.need(completion.get("timed_out", False) is False, "driver timed out")
    checks.need(completion.get("timeout_seconds") == plan["budgets"]["driver_invocation_timeout_seconds"], "driver timeout contract changed")
    argv = completion["argv"]
    checks.need(isinstance(argv, list) and all(isinstance(x, str) for x in argv), "invalid actual driver argv")
    maximum = expected_maximum(cell, plan)
    if cell["surface"] == "tcp-two-nodes":
        checks.need(len(argv) == 11, "wrong network driver argument count")
        expected = {4: plan[phase + "_ms"], 5: plan["warmup"]["network_query_driver_ms"],
                    6: plan["max_window_ms"], 7: plan["minimum_samples"], 8: maximum, 10: 5000}
        checks.need(all(argv[index] == str(value) for index, value in expected.items()), "network driver frozen numeric arguments changed")
    else:
        checks.need(len(argv) == 5 and argv[1] == ("tcp" if cell["surface"] == "tcp" else cell["mode"])
                    and argv[3] == cell["workload"] and argv[4] == str(plan[phase + "_ms"]), "wrong KV driver launch")
        expected = {"POINTS": "1024", "MIN_SAMPLES": str(plan["minimum_samples"]), "MAX_SAMPLES": str(maximum),
                    "MAX_MS": str(plan["max_window_ms"]), "WARMUP_BATCHES": str(plan["warmup"]["shared_kv_driver_batches"]), "INCREMENT": "1"}
        checks.need(all(completion["environment"].get(k) == v for k, v in expected.items()), "KV driver frozen environment changed")
    return maximum


def raw_counts(raw, cell, phase, plan, maximum, checks):
    count_key = "requests" if cell["surface"] == "tcp-two-nodes" else "samples"
    count = raw.get(count_key)
    seconds = raw.get("seconds")
    checks.need(integer(count, 1, maximum), "sample count outside frozen cap")
    checks.need(finite(seconds, positive=True), "invalid measured seconds")
    checks.need(raw.get("debug_assertions") is False, "non-release driver")
    minimum_met = count >= plan["minimum_samples"]
    time_met = seconds >= plan[phase + "_ms"] / 1000
    checks.need(type(raw.get("minimum_samples_met")) is bool and raw["minimum_samples_met"] == minimum_met,
                "incorrect minimum-sample flag")
    checks.need(type(raw.get("time_target_met")) is bool and raw["time_target_met"] == time_met,
                "incorrect time-target flag")
    checks.need((minimum_met and time_met) or count == maximum or seconds >= plan["max_window_ms"] / 1000,
                "driver stopped before its frozen termination conditions")
    if cell["surface"] == "tcp-two-nodes":
        denominator = count
        checks.need(integer(raw.get("verified_responses")) and raw["verified_responses"] == count
                    and raw.get("final_response_verified") is True and integer(raw.get("warmup_requests"), 1),
                    "network count/response/warmup metadata mismatch")
        rate = raw.get("requests_per_second")
    else:
        batch = cell["timed_commands_per_sample"]
        denominator = count * batch
        checks.need(raw.get("workload") == cell["workload"], "wrong measured workload")
        for key, expected in (("batch_commands", batch), ("commands", denominator), ("primary_commands", denominator),
                              ("completed_batches", count + plan["warmup"]["shared_kv_driver_batches"]), ("points", 0), ("hll_elements", 0)):
            checks.need(integer(raw.get(key)) and raw[key] == expected, "incorrect KV field: " + key)
        checks.need(raw.get("hll_encoding") == "none" and raw.get("final_state_verified") is True, "wrong KV fixture/final-state metadata")
        checks.need(same_number(raw.get("primary_commands_per_second"), denominator / seconds), "primary command rate mismatch")
        rate = raw.get("commands_per_second")
    checks.need(same_number(rate, denominator / seconds), "driver rate disagrees with original count/time")
    return count, denominator, seconds, minimum_met and time_met


def additional_phases(row, cell, before, after, checks):
    phases = row.get("phases")
    checks.need(isinstance(phases, dict), "missing original auxiliary process phases")
    surface = cell["surface"]
    expected = [] if surface == "commands" else ["service_started", "after_untimed_wire_control"] if surface == "tcp" else ["services_started", "seeded", "direct_setup_verified", "final_state_verified"]
    checks.need(set(phases) == set(expected), "wrong auxiliary process phase roster")
    service_roles = () if surface == "commands" else ("service",) if surface == "tcp" else ("coordinator", "peer")
    pids = {role: before["processes"][role]["pid"] for role in service_roles}
    parsed = {name: phase_sample(phases[name], service_roles, checks, expected_pids=pids) for name in expected}
    ordered = ([parsed["service_started"], before, after, parsed["after_untimed_wire_control"]] if surface == "tcp" else
               [parsed["services_started"], parsed["seeded"], parsed["direct_setup_verified"], before, after, parsed["final_state_verified"]] if surface == "tcp-two-nodes" else [before, after])
    for a, b in zip(ordered, ordered[1:]):
        checks.need(a["sample_end_ns"] <= b["sample_begin_ns"], "phase intervals overlap or reorder")
        for role in service_roles:
            checks.need(a["processes"][role]["cpu_ns"] <= b["processes"][role]["cpu_ns"], "service CPU regressed across original phases")
            checks.need(a["processes"][role]["executable"] == b["processes"][role]["executable"], "service identity changed across phases")
    return parsed


def inspect_observation(evidence, names, directory, cell, phase, pair, position, role, plan, checks, external):
    arm = plan[phase + "_roles"][role]
    out = {"directory": directory, "pair": pair, "position": position, "role": role, "phase": phase, "actual_arm": arm,
           "metrics": {}, "metric_valid": False, "sampling_valid": False, "row_present": directory + "/result.json" in names,
           "present": any(name.startswith(directory + "/") for name in names), "inputs": {}, "missing_inputs": [],
           "independent_functional_gate": external.get("independent_functional_gate"), "source_gate": external.get("source_gate"),
           "elf_identity": external.get("elf_identity"), "outer_gate_scope": "supplied by independent outer audit; not inferred from producer flags"}
    files = {"raw": "measurement/driver-raw.json", "hist": "measurement/histogram.txt", "before": "measurement/ready-processes.json",
             "after": "measurement/measured-processes.json", "command": "measurement/command.json", "completion": "measurement/completion.json",
             "stdout": "measurement/stdout.log"}
    paths = {key: directory + "/" + suffix for key, suffix in files.items()}
    for key, path in paths.items():
        if path in names:
            try:
                out["inputs"][key] = {"path": path, **evidence.body(path)}
            except (KeyError, TypeError, ValueError, OSError) as error:
                checks.error(path, error)
                out["missing_inputs"].append(path)
        else:
            out["missing_inputs"].append(path)
    if not out["present"]:
        return out
    if out["missing_inputs"]:
        if out["row_present"]:
            checks.error(directory, "published completed observation is missing original metric input")
        return out
    error_start = len(checks.errors)
    try:
        for key in ("independent_functional_gate", "source_gate"):
            checks.need(external.get(key) is None or type(external.get(key)) is bool, "outer gate must be bool or None")
        checks.need("source_arm" not in external or external["source_arm"] == arm, "outer source arm does not match frozen role")
        raw, before_raw, after_raw, command, completion = (read_json(evidence, paths[key]) for key in ("raw", "before", "after", "command", "completion"))
        maximum = check_launch(command, completion, raw, cell, phase, plan, checks)
        count, denominator, seconds, sampling_valid = raw_counts(raw, cell, phase, plan, maximum, checks)
        hist = histogram(evidence.read(paths["hist"]), count, checks)
        check_histogram_elapsed(hist, seconds, checks)
        for p in (50, 99):
            checks.need(same_number(raw.get(f"p{p}_us"), hist[f"p{p}_us"], abs_tol=1e-9), "driver percentile differs from original histogram")
        before = phase_sample(before_raw, ROLES[cell["surface"]], checks)
        after = phase_sample(after_raw, ROLES[cell["surface"]], checks,
                             expected_pids={k: v["pid"] for k, v in before["processes"].items()})
        client_role = "embedded" if cell["surface"] == "commands" else "client"
        checks.need(integer(completion.get("pid"), 1) and completion["pid"] == before["processes"][client_role]["pid"], "driver PID does not match process sampling")
        timing = [completion.get("launch_ns"), before["sample_begin_ns"], before["sample_end_ns"], completion.get("release_ns"),
                  completion.get("measured_barrier_ns"), after["sample_begin_ns"], after["sample_end_ns"], completion.get("ended_ns")]
        checks.need(all(integer(x) for x in timing) and timing == sorted(timing), "invalid ready/run/measured/finish interval ordering")
        barrier = (completion["measured_barrier_ns"] - completion["release_ns"]) / 1e9
        checks.need(same_number(completion.get("barrier_wall_seconds"), barrier) and seconds <= barrier + 1e-9,
                    "driver elapsed time escapes measured barriers")
        lines = [strict_json(line) for line in evidence.read(paths["stdout"]).splitlines() if line.strip()]
        checks.need(lines == [{"phase": "ready"}, {"phase": "measured"}, raw], "original stdout barriers/raw disagree")
        values, cpu = derive_metrics(cell["surface"], before, after, denominator, seconds, hist["p99_us"], checks)
        checks.need(set(values) == set(plan["gate_metrics_by_surface"][cell["surface"]]), "derived metric roster differs from frozen roster")
        if cell["surface"] == "tcp-two-nodes":
            wire = {}
            for key, suffix in (("request", "inputs/request.bin"), ("response", "inputs/oracle.bin")):
                name = directory + "/" + suffix
                checks.need(name in names, "missing original network input " + key)
                body = evidence.body(name)
                checks.need(integer(body["bytes"], 1) and raw.get(key + "_bytes_per_op") == body["bytes"]
                            and integer(raw.get(key + "_bytes_per_op")) and integer(raw.get(key + "_bytes"))
                            and raw[key + "_bytes"] == denominator * body["bytes"], "network byte denominator mismatch")
                wire[key] = {"path": name, **body, "timed_bytes": denominator * body["bytes"]}
            out["network_denominators"] = wire
        out.update(metrics=values, cpu_deltas_ns=cpu, sample_count=count, work_denominator=denominator, seconds=seconds,
                   histogram=hist, sampling_valid=sampling_valid, before=before, after=after, maximum_samples=maximum,
                   timing=completion, latency_semantics="one completed public query" if cell["surface"] == "tcp-two-nodes" else
                   "one GET batch" if cell["workload"] == "kv-get" else "one SET-Y plus SET-X batch; P99 is not divided by two")
        if out["row_present"]:
            path = directory + "/result.json"
            out["inputs"]["observation"] = {"path": path, **evidence.body(path)}
            row = read_json(evidence, path)
            for key, expected in (("cell", cell), ("phase", phase), ("pair", pair), ("position", position), ("role", role), ("actual_arm", arm), ("maximum_samples", maximum)):
                checks.need(type(row.get(key)) is type(expected) and row[key] == expected, "published observation identity mismatch: " + key)
            checks.need(row.get("not_performance") is False, "untimed control relabeled as performance")
            checks.need(row.get("raw") == raw and row.get("before") == before_raw and row.get("after") == after_raw,
                        "published observation changed original metric inputs")
            checks.need(type(row.get("valid_observation")) is bool and row["valid_observation"] == sampling_valid,
                        "producer sample/time validity flag differs from raw evidence")
            checks.need(set(row.get("metrics", {})) == set(values) and all(same_number(row["metrics"][key], value) for key, value in values.items()),
                        "producer metrics disagree with independent reconstruction")
            out["auxiliary_phases"] = additional_phases(row, cell, before, after, checks)
        else:
            out["auxiliary_phases_missing"] = True
        out["metric_valid"] = len(checks.errors) == error_start
    except (Invalid, KeyError, TypeError, ValueError, AttributeError, OverflowError, OSError) as error:
        checks.error(directory, error)
    out["errors"] = checks.errors[error_start:]
    return out


def metric_limits(name, plan):
    kind = ("p99_us" if name == "p99_us" else "throughput" if name.endswith("per_second") else
            "cpu_per_command_or_query" if "cpu_ns" in name else "rss_kib" if name.endswith("rss_kib") else "pss_kib")
    return plan["thresholds_inclusive"][kind]


def compare_observations(rows, cell, phase, plan):
    indexed = {(row["pair"], row["role"]): row for row in rows}
    result = {"ratios": {}, "unknown": {}, "medians": {}, "limits": {}, "adverse": {}, "threshold_adverse_pairs": {}, "directional_adverse_pairs": {}}
    for metric in plan["gate_metrics_by_surface"][cell["surface"]]:
        ratios, unknown, threshold_pairs, directional_pairs = [], [], [], []
        lower, upper = metric_limits(metric, plan)
        for pair in range(6):
            a, b = indexed.get((pair, "control")), indexed.get((pair, "candidate"))
            reason, ratio = None, None
            if a is None or b is None or not a.get("present") or not b.get("present"):
                reason = "missing_pair_member"
            elif not a.get("metric_valid") or not b.get("metric_valid"):
                reason = "invalid_or_incomplete_raw_metric_evidence"
            else:
                x, y = a["metrics"].get(metric), b["metrics"].get(metric)
                if not finite(x, positive=True) or not finite(y, positive=True):
                    reason = "missing_nonpositive_or_nonfinite_metric"
                else:
                    ratio = y / x
                    if not math.isfinite(ratio):
                        ratio, reason = None, "nonfinite_ratio"
            ratios.append(ratio)
            if reason:
                unknown.append({"pair": pair, "reason": reason})
            else:
                if (ratio < 1 if metric.endswith("per_second") else ratio > 1):
                    directional_pairs.append({"pair": pair, "ratio": ratio})
                if (ratio < lower if metric.endswith("per_second") else ratio > upper):
                    threshold_pairs.append({"pair": pair, "ratio": ratio})
        median = None if unknown else statistics.median(ratios)
        result["ratios"][metric], result["unknown"][metric], result["medians"][metric] = ratios, unknown, median
        result["limits"][metric] = [lower, upper]
        result["threshold_adverse_pairs"][metric] = threshold_pairs
        result["directional_adverse_pairs"][metric] = directional_pairs
        if median is not None and (median < lower if metric.endswith("per_second") else median > upper):
            result["adverse"][metric] = median
    complete = len(rows) == 12 and set(indexed) == {(pair, role) for pair in range(6) for role in ("control", "candidate")} and all(row.get("metric_valid") for row in rows)
    sampling = complete and all(row.get("sampling_valid") for row in rows)
    row_complete = all(row.get("row_present") for row in rows) and len(rows) == 12
    known = not any(result["unknown"].values())
    stable = sampling and row_complete and known and all(result["limits"][key][0] <= value <= result["limits"][key][1]
                                                       for key, value in result["medians"].items())
    outer = None
    gates = [row.get(key) for row in rows for key in ("independent_functional_gate", "source_gate")]
    if any(value is False for value in gates):
        outer = False
    elif len(gates) == 24 and all(value is True for value in gates):
        outer = True
    result.update(numeric_complete=complete, sampling_complete=sampling, observation_files_complete=row_complete,
                  numeric_aa_stable=stable if phase == "aa" else None, outer_gates=outer,
                  independent_complete=sampling and row_complete and known and outer is True,
                  conclusion="unresolved_numeric_or_sampling" if not sampling or not row_complete or not known else
                  "aa_numerically_stable" if phase == "aa" and stable else "aa_numerically_unstable" if phase == "aa" else
                  "numerically_valid_adverse" if result["adverse"] else "numerically_valid_no_declared_adverse",
                  adopt=False)
    identity_pairs = []
    for pair in range(6):
        arms = {role: indexed.get((pair, role), {}) for role in ("control", "candidate")}
        identities = {}
        for process_role in ROLES[cell["surface"]]:
            values = {}
            for role, row in arms.items():
                executable = row.get("before", {}).get("processes", {}).get(process_role, {}).get("executable", {})
                values[role] = executable.get("prehashed_sha256")
            identities[process_role] = dict(values, equal=None if any(v is None for v in values.values()) else values["control"] == values["candidate"])
        identity_pairs.append({"pair": pair, "roles": identities,
                               "outer_identity_verified": all(row.get("source_gate") is True for row in arms.values())})
    result["same_elf_control_receipts"] = identity_pairs
    result["same_elf_scope"] = "Sampled prehashed identities are hints until outer original-ELF proof. Equal client ELF alone is not equal complete execution. No ratios are replaced or waived for identity controls."
    return result


def audit_metrics(evidence, frozen_contract, observation_refs=None):
    """Return complete arithmetic and missing-data reports for the fixed plan.

    observation_refs is a mapping keyed by relative observation directory. Each
    entry may contain independent_functional_gate/source_gate (bool or None),
    source_arm and elf_identity. Missing external gates never become True.
    """
    checks = Checks()
    report = {"schema": "pr158.g.ts-hot.independent-metrics.v1", "baseline": BASE, "candidate": CANDIDATE,
              "measurement_sha256": MEASUREMENT, "cells": [], "checks": 0, "errors": checks.errors,
              "adopt": False, "product_accepted": False,
              "scope": "original driver/histogram/process-receipt arithmetic; source/ELF/network/WAL/functional proofs are independent outer gates"}
    try:
        plan, names = frozen_measurement(frozen_contract), names_of(evidence)
        refs = {} if observation_refs is None else observation_refs
        checks.need(isinstance(refs, dict), "observation_refs must be a mapping")
        expected_dirs = set()
        for index, cell in enumerate(plan["cells_in_order"]):
            entry = {"index": index, "cell": cell, "stages": {}, "errors": []}
            report["cells"].append(entry)
            for phase in ("aa", "ab"):
                stage_dir = f"cells/{index:02d}/{phase}"
                stage = {"directory": stage_dir, "phase": phase, "observations": []}
                entry["stages"][phase] = stage
                previous_end = None
                for pair, order in enumerate(PAIR_ORDER):
                    for position, role in enumerate(order):
                        directory = f"{stage_dir}/pair-{pair}-{position}-{role}"
                        expected_dirs.add(directory)
                        row = inspect_observation(evidence, names, directory, cell, phase, pair, position, role, plan, checks, refs.get(directory, {}))
                        stage["observations"].append(row)
                        if row.get("metric_valid"):
                            timing = row["timing"]
                            if previous_end is not None and timing["launch_ns"] < previous_end:
                                checks.error(directory, "measured observation order differs from frozen balanced order")
                                row["metric_valid"] = False
                            previous_end = timing["ended_ns"]
                stage["recomputed"] = compare_observations(stage["observations"], cell, phase, plan)
                path = stage_dir + "/result.json"
                stage["producer_result_present"] = path in names
                stage["present"] = any(row["present"] for row in stage["observations"]) or path in names
                if path in names:
                    try:
                        stage["producer_result_input"] = {"path": path, **evidence.body(path)}
                        value = read_json(evidence, path)
                        checks.need(value.get("cell") == cell and value.get("phase") == phase, "wrong stage result identity")
                        stage["producer_complete_claim"] = value.get("complete")
                        if value.get("complete") is True:
                            own = stage["recomputed"]
                            checks.need(own["numeric_complete"] and own["observation_files_complete"], "complete stage claim lacks all original observations")
                            old = value["comparison"]
                            for key in ("ratios", "medians", "adverse"):
                                checks.need(old.get(key) == own[key], "producer stage " + key + " differs from independent six-pair arithmetic")
                            checks.need(old.get("aa_stable") == own["numeric_aa_stable"], "producer AA decision differs from raw arithmetic")
                    except (Invalid, KeyError, TypeError, ValueError, AttributeError, OSError) as error:
                        checks.error(path, error)
            aa, ab = entry["stages"]["aa"], entry["stages"]["ab"]
            numeric = aa["recomputed"]
            skip_path = f"cells/{index:02d}/ab-skipped.json"
            skipped = skip_path in names
            decision = {"skip_record_present": skipped, "ab_present": ab["present"],
                        "numeric_aa_stable": numeric["numeric_aa_stable"], "outer_aa_gate": numeric["outer_gates"],
                        "execution_authorized_by_metrics": False}
            if skipped:
                try:
                    decision["skip_input"] = {"path": skip_path, **evidence.body(skip_path)}
                    skip = read_json(evidence, skip_path)
                    checks.need(skip.get("cell_index") == index and skip.get("cell") == cell and skip.get("phase") == "ab"
                                and skip.get("status") == "skipped_own_aa_unstable_or_unknown" and skip.get("no_rerun") is True
                                and skip.get("not_verified") is True and skip.get("exact_aa_path") == f"cells/{index:02d}/aa/result.json",
                                "incorrect own-AA skip receipt")
                    checks.need(not ab["present"] and not numeric["numeric_aa_stable"], "AB skipped after stable numeric AA or also executed")
                    checks.need(aa.get("producer_complete_claim") is True, "AA skip lacks completed original AA stage")
                except (Invalid, KeyError, TypeError, ValueError, AttributeError, OSError) as error:
                    checks.error(skip_path, error)
            if ab["present"] and not numeric["numeric_aa_stable"]:
                checks.error(ab["directory"], "AB exists without passing its own complete numeric AA")
            decision["status"] = ("ab_numerically_required_outer_gate_pending" if numeric["numeric_aa_stable"] and numeric["outer_gates"] is not True else
                                  "ab_required" if numeric["numeric_aa_stable"] else "own_aa_skip_observed" if skipped else
                                  "unresolved_aa_or_uncompleted_schedule")
            entry["aa_to_ab"] = decision
        for directory in sorted(set(refs) - expected_dirs):
            checks.error(directory, "outer observation refs contain an undeclared observation")
        unexpected = set()
        for name in names:
            if name.startswith("cells/") and "/pair-" in name:
                directory = "/".join(name.split("/")[:4])
                if directory not in expected_dirs:
                    unexpected.add(directory)
        report["unexpected_observation_directories"] = sorted(unexpected)
        for directory in sorted(unexpected):
            checks.error(directory, "undeclared/repeated observation directory")
        stages = [value for cell in report["cells"] for value in cell["stages"].values()]
        observations = [row for stage in stages for row in stage["observations"]]
        report["counts"] = {"declared_cells": 24, "declared_stages": 48, "declared_observation_slots": 576,
                            "present_observations": sum(row["present"] for row in observations),
                            "metric_valid_observations": sum(row["metric_valid"] for row in observations),
                            "sampling_valid_observations": sum(row["metric_valid"] and row["sampling_valid"] for row in observations),
                            "numeric_aa_stable_cells": sum(cell["stages"]["aa"]["recomputed"]["numeric_aa_stable"] for cell in report["cells"]),
                            "skipped_ab_cells": sum(cell["aa_to_ab"]["skip_record_present"] for cell in report["cells"]),
                            "present_ab_cells": sum(cell["stages"]["ab"]["present"] for cell in report["cells"])}
        report["negative_cells"] = [{"cell": cell["index"], "phase": phase, "adverse": stage["recomputed"]["adverse"]}
                                    for cell in report["cells"] for phase, stage in cell["stages"].items() if stage["recomputed"]["adverse"]]
        report["unresolved_cells"] = [{"cell": cell["index"], "phase": phase, "reason": stage["recomputed"]["conclusion"]}
                                      for cell in report["cells"] for phase, stage in cell["stages"].items()
                                      if not stage["recomputed"]["independent_complete"]]
    except (Invalid, KeyError, TypeError, ValueError, AttributeError, OSError) as error:
        checks.error("audit", error)
    report["checks"] = checks.count
    report["verification_error_count"] = len(checks.errors)
    report["no_arithmetic_verification_errors"] = not checks.errors
    return report
