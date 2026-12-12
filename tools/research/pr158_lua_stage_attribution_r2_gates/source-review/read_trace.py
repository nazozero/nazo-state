"""Read bounded diagnostic traces after the owning product group has retired.

PID arguments must come from the retained original runner/owner receipts. This
reader does not inspect live processes or independently invent PID ownership.
"""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re

PHASES = [
    "root", "prepare", "vm_create", "runtime_bootstrap", "new_state", "stdlib_open",
    "policy_and_wrapper", "base_api", "data_libraries", "protected_environment",
    "protected_text_compile", "protected_dump", "protected_text_eval",
    "protected_bytecode_eval", "protected_factory", "user_compile", "invoke",
    "invoke_setup", "invoke_call", "function_call", "capture_setup", "vm_execute",
    "rust_callback", "redis_callback", "redis_arguments", "redis_dispatch",
    "redis_reply", "reply_encode", "scope_invalidate", "prepared_owner_drop",
    "temporary_vm_drop", "calibration",
]
COUNTERS = [
    "registry_map_hit", "registry_scan", "registry_scan_elements", "registry_append",
    "registry_non_dedup_append", "trampoline_scan", "trampoline_scan_elements", "callback_create",
]
MAX_FILE_BYTES = 2 * 1024 * 1024
LIMIT = 64


def need(value, label):
    if not value:
        raise ValueError(label)


def number(value):
    need(re.fullmatch(r"0|[1-9][0-9]*", value) is not None, "non-canonical integer")
    result = int(value)
    need(result < 2**64, "u64 overflow")
    return result


def identity(path):
    body = path.read_bytes()
    return {"path": str(path), "bytes": len(body), "sha256": hashlib.sha256(body).hexdigest()}


def parse_trace(path, window, pids):
    need(path.is_file() and not path.is_symlink(), "trace must be an owned regular file")
    need(0 < path.stat().st_size <= MAX_FILE_BYTES, "empty or unbounded trace")
    raw = path.read_bytes()
    need(raw.endswith(b"\n"), "partial final row")
    lines = [line.split(",") for line in raw.decode("ascii").splitlines()]
    need(all(line and line[0] for line in lines), "empty trace row")
    calibration = window == "calibration"
    header = None
    initialization = None
    if not calibration:
        header = lines.pop(0)
        need(len(header) == 7 and header[:2] == ["H", "pr158-lua-stage-v1"], "header schema")
        pid, tid, skip, limit = map(number, (header[2], header[3], header[5], header[6]))
        need(header[4] == window and limit == LIMIT, "window or cap mismatch")
        need(skip == (0 if window == "cold" else 1024), "skip mismatch")
        need(pid in pids and tid > 0, "header PID not in supplied owned PID set")
        need(path.name == f"lua-stage-{pid}-{tid}.csv", "filename identity mismatch")
        initialization = lines.pop(0)
        need(len(initialization) == 4 and initialization[0] == "I", "missing init receipt")
        initialization = list(map(number, initialization[1:]))
        need(initialization[2] == 1, "invalid initialization clock")
    else:
        skip, limit = 0, LIMIT
        pid = tid = None
    records = []
    i = 0
    while i < len(lines):
        line = lines[i]
        need(len(line) == 10 and line[0] == "R", "record header")
        rp, rt, ordinal, entry, kind, valid, panicking, clocks, depths = map(number, line[1:])
        need(rp in pids and rt > 0, "record PID not supplied as owned")
        if calibration and pid is None:
            pid, tid = rp, rt
        need((rp, rt) == (pid, tid), "record changed process/thread owner")
        need(ordinal == skip + len(records) and len(records) < limit, "missing, duplicate or excess ordinal")
        need(valid == 1 and panicking == clocks == depths == 0, "invalid diagnostic record")
        need((entry, kind) == (255, 255) if calibration else entry <= 2 and kind <= 5, "entry/kind range")
        i += 1
        stats = {}
        counters = {}
        while i < len(lines) and lines[i][0] == "S":
            row = lines[i]
            need(len(row) == 8, "phase row width")
            phase = number(row[1])
            need(phase < len(PHASES) and row[2] == PHASES[phase] and phase not in stats, "phase identity or duplicate")
            calls, iw, ic, ew, ec = map(number, row[3:])
            need(calls > 0 and ew <= iw and ec <= ic, "phase interval accounting")
            stats[phase] = {"calls": calls, "inclusive_wall_ns": iw, "inclusive_cpu_ns": ic,
                            "exclusive_wall_ns": ew, "exclusive_cpu_ns": ec}
            i += 1
        while i < len(lines) and lines[i][0] == "C":
            row = lines[i]
            need(len(row) == 5, "counter row width")
            phase, counter, value = map(number, (row[1], row[2], row[4]))
            need(phase in stats and counter < len(COUNTERS) and row[3] == COUNTERS[counter], "counter identity")
            need(value > 0 and (phase, counter) not in counters, "counter duplicate or zero")
            counters[phase, counter] = value
            i += 1
        need(i < len(lines), "missing record end")
        end = lines[i]
        need(len(end) == 4 and end[0] == "E", "record end schema")
        need(list(map(number, end[1:])) == [ordinal, len(stats), len(counters)], "record end counts")
        i += 1
        need(0 in stats and stats[0]["calls"] == 1, "one root interval required")
        for clock in ("wall", "cpu"):
            root = stats[0][f"inclusive_{clock}_ns"]
            need(root > 0, "empty root interval")
            need(sum(s[f"exclusive_{clock}_ns"] for s in stats.values()) == root, "exclusive phases do not conserve root")
        writer = None
        if not calibration:
            need(i < len(lines), "missing writer receipt")
            row = lines[i]
            need(len(row) == 5 and row[0] == "W", "writer schema")
            wo, ww, wc, wvalid = map(number, row[1:])
            need(wo == ordinal and wvalid == 1, "writer ordinal/clock")
            writer = {"wall_ns": ww, "cpu_ns": wc}
            i += 1
        else:
            need(set(stats) == {0, 31}, "calibration has unexpected product phase")
            need(stats[31]["calls"] == (64 if ordinal % 2 == 0 else 128), "calibration span count")
            need(not counters, "calibration has product counters")
        records.append({"ordinal": ordinal, "entry": entry, "kind": kind,
                        "phases": {PHASES[k]: v for k, v in stats.items()},
                        "counters": [{"phase": PHASES[p], "counter": COUNTERS[c], "value": v}
                                     for (p, c), v in counters.items()], "writer": writer})
    need(records or window == "warm", "no real timed records")
    if calibration:
        need(len(records) == LIMIT, "incomplete calibration sample")
    return {"source": {"path": str(path), "bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()},
            "pid": pid, "tid": tid, "window": window, "skip": skip, "limit": limit,
            "record_count": len(records), "full_window": len(records) == limit,
            "initialization": initialization, "records": records}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", required=True, type=Path)
    parser.add_argument("--window", required=True, choices=("cold", "warm", "calibration"))
    parser.add_argument("--pid", required=True, action="append", type=int)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    need(args.directory.is_absolute() and args.directory.is_dir(), "absolute retired trace directory required")
    need(not args.output.exists(), "keep prior diagnostic output")
    pids = set(args.pid)
    need(all(p > 0 for p in pids), "positive owned PIDs required")
    files = sorted(args.directory.glob("*.csv"))
    need(files, "no trace files")
    reports = [parse_trace(path, args.window, pids) for path in files]
    need(len({(r["pid"], r["tid"]) for r in reports}) == len(reports), "duplicate trace owner")
    need({r["pid"] for r in reports if r["full_window"]} == pids, "each supplied Lua process must have one complete 64-record window")
    groups = defaultdict(lambda: {"records": 0, "exclusive_cpu_ns": defaultdict(int),
                                  "exclusive_wall_ns": defaultdict(int), "counters": defaultdict(int)})
    for report in reports:
        for record in report["records"]:
            group = groups[f'{report["pid"]}:{report["tid"]}:{record["entry"]}:{record["kind"]}']
            group["records"] += 1
            for phase, data in record["phases"].items():
                group["exclusive_cpu_ns"][phase] += data["exclusive_cpu_ns"]
                group["exclusive_wall_ns"][phase] += data["exclusive_wall_ns"]
            for item in record["counters"]:
                group["counters"][item["phase"] + ":" + item["counter"]] += item["value"]
    result = {"schema": "pr158-lua-stage-independent-trace-read-r1", "trace_valid": True,
              "normal_performance_evidence": False, "performance_accepted": False,
              "reader": identity(Path(__file__)), "supplied_owned_pids": sorted(pids),
              "ownership_scope": "PIDs supplied from separate actual owned runner receipts; no live process inspection by this reader.",
              "clock_scope": "Current executing thread; no process CPU substitution.",
              "records_are": "Bounded outer ingress pieces, not a promised one-record-per-command ABI.",
              "partial_windows_retained": [r["source"]["path"] for r in reports if not r["full_window"]],
              "warm_threads_without_selected_records": [r["source"]["path"] for r in reports if not r["record_count"]],
              "files": reports, "group_totals": dict(groups),
              "interpretation": "Exclusive sums conserve each root. Nested inclusive phases overlap. No calibration subtraction, P99, normal-speedup or adoption claim."}
    args.output.write_text(json.dumps(result, indent=2, sort_keys=True) + "\n")
    print(json.dumps({"trace_valid": True, "files": len(reports),
                      "records": sum(r["record_count"] for r in reports), "output": identity(args.output)}))


if __name__ == "__main__":
    main()
