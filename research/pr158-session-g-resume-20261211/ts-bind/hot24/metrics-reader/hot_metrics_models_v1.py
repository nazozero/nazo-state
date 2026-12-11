#!/usr/bin/env python3
"""Deterministic, in-memory counterexamples for the independent hot24 reader.

No future artifact, production process, Rust toolchain, network, or producer
Python module is loaded. Synthetic raw files are never presented as real runs.
"""
import argparse
import copy
from datetime import datetime, timezone
import hashlib
import importlib.util
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("independent_hot_metrics", HERE / "hot_metrics_v1.py")
metrics = importlib.util.module_from_spec(spec)
spec.loader.exec_module(metrics)


class MemoryEvidence:
    def __init__(self, data):
        self.data = data
        self.reads = []
    @property
    def names(self):
        return tuple(self.data)
    def read(self, path):
        self.reads.append(path)
        return self.data[path]
    def json(self, path):
        return json.loads(self.read(path))
    def body(self, path):
        data = self.read(path)
        return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def dump(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":"), allow_nan=False) + "\n").encode()


def put(data, path, value):
    data[path] = dump(value)


def expected_metrics(surface, denominator, seconds, p99):
    # Independent explicit expectations; not computed with the module under test.
    if surface == "commands":
        return {"commands_per_second": denominator / seconds, "cpu_ns_per_command": 10000,
                "p99_us": p99, "rss_kib": 20000, "pss_kib": 10000}
    if surface == "tcp":
        return {"commands_per_second": denominator / seconds, "service_cpu_ns_per_command": 10000,
                "client_cpu_ns_per_command": 20000, "total_cpu_ns_per_command": 30000,
                "p99_us": p99, "service_rss_kib": 20000, "service_pss_kib": 10000,
                "client_rss_kib": 21000, "client_pss_kib": 10500,
                "total_rss_kib": 41000, "total_pss_kib": 20500}
    return {"requests_per_second": denominator / seconds, "coordinator_cpu_ns_per_op": 10000,
            "peer_cpu_ns_per_op": 20000, "service_cpu_ns_per_op": 30000, "client_cpu_ns_per_op": 30000,
            "total_cpu_ns_per_op": 60000, "p99_us": p99,
            "coordinator_rss_kib": 20000, "coordinator_pss_kib": 10000,
            "peer_rss_kib": 21000, "peer_pss_kib": 10500, "service_rss_kib": 41000, "service_pss_kib": 20500,
            "client_rss_kib": 22000, "client_pss_kib": 11000, "total_rss_kib": 63000, "total_pss_kib": 31500}


def sample(roles, all_roles, serial, when, counters):
    processes = {}
    for ordinal, role in enumerate(roles):
        original_index = all_roles.index(role)
        pid = 10000 + serial * 10 + original_index
        processes[role] = {"pid": pid, "sample_begin_ns": when + ordinal * 10 + 1,
            "sample_end_ns": when + ordinal * 10 + 9, "cpu_ns": counters[role],
            "rss_kib": 20000 + 1000 * original_index, "pss_kib": 10000 + 500 * original_index,
            "peak_rss_kib": 40000 + 1000 * original_index,
            "executable": {"pid": pid, "prehashed_sha256": "a" * 64,
                "proc_exe": "/synthetic/never-executed", "actual_stat": {"inode": serial * 10 + original_index + 1}}}
    return {"sample_begin_ns": when, "sample_end_ns": when + len(roles) * 10 + 10,
            "processes": processes, "scope": "synthetic sequential sampling"}


def observation(data, directory, cell, phase, pair, position, role, plan, serial):
    surface = cell["surface"]
    seconds = plan[phase + "_ms"] / 1000
    count = 1000
    denominator = count * cell["timed_commands_per_sample"]
    roles = metrics.ROLES[surface]
    t = 10_000_000_000 + serial * 10_000_000_000
    initial_cpu = {role: 1_000_000 + 10000 * ordinal for ordinal, role in enumerate(roles)}
    final_cpu = {role: initial_cpu[role] + denominator * 10000 * (ordinal + 1) for ordinal, role in enumerate(roles)}
    before = sample(roles, roles, serial, t + 10000, initial_cpu)
    released = before["sample_end_ns"] + 1000
    arrived = released + int(seconds * 1e9) + 2000
    after = sample(roles, roles, serial, arrived + 1000, final_cpu)
    maximum = metrics.expected_maximum(cell, plan)
    binary = {"path": "/synthetic/never-executed", "sha256": "a" * 64}
    if surface == "tcp-two-nodes":
        argv = [binary["path"], "1234", "/synthetic/request", "/synthetic/oracle", str(plan[phase + "_ms"]),
                "200", "15000", "1000", str(maximum), "/synthetic/histogram", "5000"]
        raw = {"seconds": seconds, "requests": count, "requests_per_second": count / seconds,
               "p50_us": 1.0, "p99_us": 1.0, "request_bytes": count * 4, "response_bytes": count * 5,
               "request_bytes_per_op": 4, "response_bytes_per_op": 5, "minimum_samples_met": True,
               "time_target_met": True, "warmup_requests": 3, "verified_responses": count,
               "final_response_verified": True, "response_checksum_fnv1a64": "0000000000000000", "debug_assertions": False}
        environment = {}
        data[directory + "/inputs/request.bin"] = b"PING"
        data[directory + "/inputs/oracle.bin"] = b"+OK\r\n"
    else:
        argv = [binary["path"], "tcp" if surface == "tcp" else cell["mode"], "1234" if surface == "tcp" else "/synthetic/state",
                cell["workload"], str(plan[phase + "_ms"])]
        raw = {"workload": cell["workload"], "seconds": seconds, "samples": count, "commands": denominator,
               "primary_commands": denominator, "commands_per_second": denominator / seconds,
               "primary_commands_per_second": denominator / seconds, "p50_us": 1.0, "p99_us": 1.0,
               "minimum_samples_met": True, "time_target_met": True, "final_state_verified": True,
               "final_checksum": 1, "checksum": 2, "completed_batches": 1004,
               "batch_commands": cell["timed_commands_per_sample"], "points": 0, "increment": 0, "initial_count": 0,
               "hll_elements": 0, "hll_expected_count": 0, "hll_encoding": "none", "debug_assertions": False}
        environment = {"POINTS": "1024", "MIN_SAMPLES": "1000", "MAX_SAMPLES": str(maximum), "MAX_MS": "15000",
                       "WARMUP_BATCHES": "4", "INCREMENT": "1", "HISTOGRAM": "/synthetic/histogram"}
    command = {"argv": argv, "cwd": "/synthetic/observation", "affinity_cpus": [6], "binary": binary,
               "environment": environment, "started_at": "synthetic", "launch_ns": t, "timeout_seconds": 90}
    completion = dict(command, pid=before["processes"]["embedded" if surface == "commands" else "client"]["pid"],
                      exit_code=0, release_ns=released, measured_barrier_ns=arrived,
                      barrier_wall_seconds=(arrived - released) / 1e9, ended_ns=after["sample_end_ns"] + 1000, ended_at="synthetic")
    base = directory + "/measurement/"
    for name, value in (("command.json", command), ("completion.json", completion), ("driver-raw.json", raw),
                        ("ready-processes.json", before), ("measured-processes.json", after)):
        put(data, base + name, value)
    data[base + "histogram.txt"] = b"1000 1000\n"
    data[base + "stdout.log"] = dump({"phase": "ready"}) + dump({"phase": "measured"}) + dump(raw)
    phases = {}
    if surface != "commands":
        services = ("service",) if surface == "tcp" else ("coordinator", "peer")
        initial = {key: initial_cpu[key] - 100 for key in services}
        final = {key: final_cpu[key] + 100 for key in services}
        if surface == "tcp":
            phases["service_started"] = sample(services, roles, serial, t - 10000, initial)
            phases["after_untimed_wire_control"] = sample(services, roles, serial, after["sample_end_ns"] + 10000, final)
        else:
            for ordinal, name in enumerate(("services_started", "seeded", "direct_setup_verified")):
                phases[name] = sample(services, roles, serial, t - 30000 + ordinal * 10000,
                                      {key: initial[key] + ordinal for key in services})
            phases["final_state_verified"] = sample(services, roles, serial, after["sample_end_ns"] + 10000, final)
    row = {"cell": cell, "actual_arm": plan[phase + "_roles"][role], "phase": phase, "pair": pair, "position": position,
           "role": role, "maximum_samples": maximum, "not_performance": False, "valid_observation": True,
           "raw": raw, "before": before, "after": after, "phases": phases,
           "metrics": expected_metrics(surface, denominator, seconds, 1.0)}
    put(data, directory + "/result.json", row)
    return row


def model(plan, cell_index, phases=("aa", "ab")):
    data, refs = {}, {}
    cell = plan["cells_in_order"][cell_index]
    for phase_index, phase in enumerate(phases):
        for pair, order in enumerate(metrics.PAIR_ORDER):
            for position, role in enumerate(order):
                directory = f"cells/{cell_index:02d}/{phase}/pair-{pair}-{position}-{role}"
                serial = phase_index * 12 + pair * 2 + position
                observation(data, directory, cell, phase, pair, position, role, plan, serial)
                refs[directory] = {"independent_functional_gate": True, "source_gate": True,
                                   "source_arm": plan[phase + "_roles"][role],
                                   "elf_identity": {"role": "synthetic-only", "sha256": "a" * 64, "bytes": 1}}
        names = plan["gate_metrics_by_surface"][cell["surface"]]
        summary = {"cell": cell, "phase": phase, "complete": True,
                   "comparison": {"ratios": {name: [1.0] * 6 for name in names}, "medians": {name: 1.0 for name in names},
                                  "adverse": {}, "aa_stable": True if phase == "aa" else None}}
        put(data, f"cells/{cell_index:02d}/{phase}/result.json", summary)
    return data, refs


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--contract", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    contract = json.loads(args.contract.read_bytes())
    plan = metrics.frozen_measurement(args.contract)
    rows = []
    def check(label, condition):
        rows.append({"case": label, "passed": bool(condition)})
        if not condition:
            raise AssertionError(label)
    def reject(label, function):
        try:
            function()
        except (metrics.Invalid, ValueError):
            check(label, True)
        else:
            check(label, False)
    def audit(data, refs=None):
        ev = MemoryEvidence(data)
        result = metrics.audit_metrics(ev, contract, refs)
        if any("/bodies/" in x or x.endswith(".elf") for x in ev.reads):
            raise AssertionError("metrics reader read an ELF body")
        return result
    def mutate(data, path, function):
        changed = copy.deepcopy(data)
        value = json.loads(changed[path])
        function(value)
        put(changed, path, value)
        return changed
    def negative(label, data, refs):
        result = audit(data, refs)
        check(label, result["verification_error_count"] > 0 and not result["product_accepted"] and not result["adopt"])

    started = datetime.now(timezone.utc).isoformat()
    outputs = {}
    for index, label in ((1, "embedded-set"), (7, "tcp-set"), (12, "two-node-query")):
        data, refs = model(plan, index)
        result = audit(data, refs)
        check(label + " complete original arithmetic", result["verification_error_count"] == 0)
        cell = result["cells"][index]
        check(label + " all six equal paired ratios", all(x == [1.0] * 6 for x in cell["stages"]["aa"]["recomputed"]["ratios"].values()))
        check(label + " 24 independent raw observations", result["counts"]["metric_valid_observations"] == 24)
        check(label + " outer gates preserved", cell["stages"]["aa"]["recomputed"]["independent_complete"])
        first = cell["stages"]["aa"]["observations"][0]
        check(label + " independent expected role sums", first["metrics"] == expected_metrics(plan["cells_in_order"][index]["surface"], 2000 if index in (1, 7) else 1000, 1.0, 1.0))
        check(label + " missing other declared cells remain unresolved", len(result["unresolved_cells"]) == 46)
        check(label + " equal ELF role hints preserved without waived ratios", all(item["equal"] is True for item in cell["stages"]["aa"]["recomputed"]["same_elf_control_receipts"][0]["roles"].values()))
        outputs[label] = {"checks": result["checks"], "errors": result["verification_error_count"], "counts": result["counts"]}
    data, refs = model(plan, 1)
    first = "cells/01/aa/pair-0-0-candidate"
    rawpath = first + "/measurement/driver-raw.json"
    result = audit(data)
    check("no outer gates cannot become independent completion", result["cells"][1]["stages"]["aa"]["recomputed"]["numeric_aa_stable"] and not result["cells"][1]["stages"]["aa"]["recomputed"]["independent_complete"])
    reject("changed frozen threshold rejected", lambda: metrics.frozen_measurement(dict(contract, measurement=dict(plan, thresholds_inclusive={}))))
    reject("duplicate JSON key rejected", lambda: metrics.strict_json(b'{"samples":1000,"samples":1}'))
    reject("JSON NaN rejected", lambda: metrics.strict_json(b'{"seconds":NaN}'))
    quantile = metrics.histogram(b"500 99\n2000 2\n", 101, metrics.Checks())
    check("nearest rank P99 is ceil(99*101/100)", quantile["p99_rank"] == 100 and quantile["p99_us"] == 2.0)
    for label, raw, count in (("duplicate histogram bin", b"500 1\n500 1\n", 2), ("reordered histogram", b"1000 1\n500 1\n", 2),
                              ("histogram count mismatch", b"1000 1\n", 2), ("negative histogram count", b"1000 -1\n", 1),
                              ("non-source upper boundary", b"4096 1\n", 1)):
        reject(label, lambda raw=raw,count=count: metrics.histogram(raw, count, metrics.Checks()))
    negative("SET denominator not one command", mutate(data, rawpath, lambda x: x.update(commands=x["samples"])), refs)
    negative("bool is not a raw integer count", mutate(data, rawpath, lambda x: x.update(samples=True)), refs)
    negative("false minimum flag rejected", mutate(data, rawpath, lambda x: x.update(minimum_samples_met=False)), refs)
    negative("raw rate tampering rejected", mutate(data, rawpath, lambda x: x.update(commands_per_second=x["commands_per_second"] * 1.01)), refs)
    negative("raw P99 tampering rejected", mutate(data, rawpath, lambda x: x.update(p99_us=2.0)), refs)
    negative("wrong warmup count rejected", mutate(data, rawpath, lambda x: x.update(completed_batches=x["completed_batches"] + 1)), refs)
    completion = first + "/measurement/completion.json"
    negative("nonzero driver exit rejected", mutate(data, completion, lambda x: x.update(exit_code=1)), refs)
    negative("measured barrier before release rejected", mutate(data, completion, lambda x: x.update(measured_barrier_ns=x["release_ns"] - 1)), refs)
    negative("frozen sample cap changed", mutate(data, completion, lambda x: x["environment"].update(MAX_SAMPLES="999999")), refs)
    after = first + "/measurement/measured-processes.json"
    negative("changed PID rejected", mutate(data, after, lambda x: x["processes"]["embedded"].update(pid=9999)), refs)
    negative("negative CPU interval rejected", mutate(data, after, lambda x: x["processes"]["embedded"].update(cpu_ns=0)), refs)
    negative("producer metrics not used as truth", mutate(data, first + "/result.json", lambda x: x["metrics"].update(cpu_ns_per_command=1)), refs)
    changed = copy.deepcopy(data)
    changed[first + "/measurement/histogram.txt"] = b"1000 999\n"
    negative("original histogram count governs result", changed, refs)
    changed = copy.deepcopy(data)
    changed[first + "/measurement/stdout.log"] = changed[first + "/measurement/stdout.log"].replace(b'"ready"', b'"measured"', 1)
    negative("original barrier sequence required", changed, refs)
    changed = copy.deepcopy(data)
    changed["cells/01/aa/pair-6-0-candidate/result.json"] = b"{}"
    negative("undeclared seventh pair retained as error", changed, refs)
    changed = copy.deepcopy(data)
    put(changed, "cells/01/ab-skipped.json", {"cell_index": 1, "cell": plan["cells_in_order"][1], "phase": "ab",
        "status": "skipped_own_aa_unstable_or_unknown", "no_rerun": True, "not_verified": True, "exact_aa_path": "cells/01/aa/result.json"})
    negative("stable AA cannot be skipped or combined with AB", changed, refs)
    class MissingBody(MemoryEvidence):
        def body(self, path):
            if path == rawpath:
                raise OSError("synthetic unreadable original raw member")
            return super().body(path)
    prefix = metrics.audit_metrics(MissingBody(data), contract, refs)
    check("one corrupt member cannot erase remaining plan", len(prefix["cells"]) == 24 and prefix["counts"]["metric_valid_observations"] == 23 and prefix["verification_error_count"] > 0)
    changed = copy.deepcopy(data)
    changed[rawpath] = b"[]"
    negative("malformed raw shape is retained as a verification error", changed, refs)
    modified_refs = copy.deepcopy(refs)
    modified_refs[first]["independent_functional_gate"] = False
    result = audit(data, modified_refs)
    check("outer functional failure not replaced by numeric success", result["verification_error_count"] == 0 and not result["cells"][1]["stages"]["aa"]["recomputed"]["independent_complete"])
    modified_refs[first]["source_arm"] = "candidate"
    negative("AA candidate role still exact baseline source", data, modified_refs)

    cell = plan["cells_in_order"][0]
    roster = plan["gate_metrics_by_surface"]["commands"]
    def paired(values):
        rows = []
        for pair in range(6):
            for role in ("control", "candidate"):
                row = {"pair": pair, "role": role, "present": True, "row_present": True, "metric_valid": True,
                       "sampling_valid": True, "metrics": {name: 1.0 for name in roster}}
                if role == "candidate": row["metrics"]["cpu_ns_per_command"] = values[pair]
                rows.append(row)
        return rows
    rowset = paired([0.8, 0.9, 1.0, 1.1, 1.2, 10.0])
    cmp = metrics.compare_observations(rowset, cell, "ab", plan)
    check("median of six exact ratios, not pooled or averaged", cmp["medians"]["cpu_ns_per_command"] == 1.05)
    check("all six ratios and positive directions retained", cmp["ratios"]["cpu_ns_per_command"] == [0.8, 0.9, 1.0, 1.1, 1.2, 10.0] and len(cmp["directional_adverse_pairs"]["cpu_ns_per_command"]) == 3)
    cmp = metrics.compare_observations(rowset[:-1], cell, "ab", plan)
    check("missing pair does not reduce median to five", cmp["medians"]["cpu_ns_per_command"] is None and len(cmp["ratios"]["cpu_ns_per_command"]) == 6)
    rowset = paired([1.0] * 6)
    rowset[1]["metrics"]["cpu_ns_per_command"] = 0
    cmp = metrics.compare_observations(rowset, cell, "aa", plan)
    check("zero CPU preserved as unknown, never pseudocount", cmp["medians"]["cpu_ns_per_command"] is None and not cmp["numeric_aa_stable"])
    rowset = paired([1.05] * 6)
    for row in rowset:
        if row["role"] == "candidate": row["metrics"]["p99_us"] = 1.15; row["metrics"]["commands_per_second"] = 0.95
    cmp = metrics.compare_observations(rowset, cell, "aa", plan)
    check("inclusive cost/latency/throughput boundaries pass", cmp["numeric_aa_stable"])
    rowset[1]["metrics"]["cpu_ns_per_command"] = float("inf")
    cmp = metrics.compare_observations(rowset, cell, "ab", plan)
    check("nonfinite pair is unknown without sample deletion", cmp["medians"]["cpu_ns_per_command"] is None and cmp["ratios"]["cpu_ns_per_command"][0] is None)
    rowset = paired([1.06] * 6)
    cmp = metrics.compare_observations(rowset, cell, "ab", plan)
    check("valid adverse median retained", cmp["adverse"]["cpu_ns_per_command"] == 1.06 and cmp["conclusion"] == "numerically_valid_adverse")
    invalid_count = json.loads(data[rawpath]); invalid_count.update(samples=999, commands=1998, primary_commands=1998, completed_batches=1003,
        seconds=15.0, minimum_samples_met=False, commands_per_second=1998/15, primary_commands_per_second=1998/15)
    count, work, sec, valid = metrics.raw_counts(invalid_count, plan["cells_in_order"][1], "aa", plan, 100_000_000, metrics.Checks())
    check("time-limited under-sampled observation retained invalid", count == 999 and work == 1998 and not valid)
    check("WAL cap computed from fixed budget before observations", metrics.expected_maximum(plan["cells_in_order"][5], plan) == (512 * 1024 * 1024 - 1048576 - 4 * 256) // 256)

    report = {"schema": "pr158.g.ts-hot.metrics-synthetic.v1", "started_at_utc": started,
              "finished_at_utc": datetime.now(timezone.utc).isoformat(), "synthetic_only": True, "future_artifact_read": False,
              "product_execution": False, "producer_module_imported": False, "preparation_affinity": [6,7,8],
              "module": {"path": str(HERE / "hot_metrics_v1.py"), "sha256": hashlib.sha256((HERE / "hot_metrics_v1.py").read_bytes()).hexdigest()},
              "models": {"path": str(Path(__file__).resolve()), "sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest()},
              "frozen_contract": {"path": str(args.contract), "sha256": hashlib.sha256(args.contract.read_bytes()).hexdigest()},
              "cases": rows, "case_count": len(rows), "positive_raw_models": outputs,
              "passed": all(row["passed"] for row in rows), "real_result_acceptance": False}
    args.output.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"passed": report["passed"], "cases": len(rows), "module_sha256": report["module"]["sha256"], "output": str(args.output)}))


if __name__ == "__main__":
    main()
