#!/usr/bin/env python3
"""Independently replay one private error-task allocator trace, without product execution."""
import argparse
import copy
import hashlib
import json
from pathlib import Path

USIZE_MAX = (1 << 64) - 1
LEDGER_CAPACITY = 1 << 17
EVENT_CAPACITY = 1 << 15
SLOT_FIELDS = {"pointer", "size", "align", "epoch", "observer", "state"}
EVENT_FIELDS = {"operation", "pointer", "result", "size", "requested", "align", "observer"}

COUNTERS = (
    "alloc_calls", "zeroed_calls", "realloc_calls", "dealloc_calls",
    "requested_alloc_bytes", "requested_realloc_bytes", "successful_alloc_bytes",
    "freed_bytes", "failed_allocs", "failed_reallocs", "new_live_bytes", "new_peak_bytes",
    "product_new_live_bytes", "product_new_peak_bytes", "preexisting_freed_bytes",
    "preexisting_realloc_growth", "preexisting_realloc_shrink", "observer_alloc_calls",
    "observer_requested_bytes",
)


class Replay:
    def __init__(self, baseline):
        self.checks = 0
        self.live = {}
        for slot in baseline:
            self.require(set(slot) == SLOT_FIELDS, "exact original baseline slot fields")
            for key in SLOT_FIELDS - {"observer"}:
                self.usize(slot[key], "baseline " + key)
            self.require(type(slot["observer"]) is bool, "baseline observer is boolean")
            self.require(slot["state"] == 1 and slot["epoch"] == 0, "baseline is original live inventory")
            self.valid_layout(slot["size"], slot["align"])
            pointer = slot["pointer"]
            self.require(pointer > 0 and pointer % slot["align"] == 0 and pointer not in self.live, "unique aligned non-null baseline pointer")
            self.live[pointer] = dict(slot)
        initial = sum(slot["size"] for slot in self.live.values())
        self.state = {k: 0 for k in COUNTERS}
        self.state.update(epoch=1, raw_events=0, start_total_live=initial, total_live=initial,
                          peak_total_live=initial, live_slots=len(self.live), peak_live_slots=len(self.live), errors=0)

    def require(self, value, message):
        self.checks += 1
        if not value:
            raise AssertionError(message)

    def usize(self, value, name):
        self.require(type(value) is int and 0 <= value <= USIZE_MAX, "Rust usize shape/range: " + name)

    def valid_layout(self, size, align):
        self.usize(size, "layout size")
        self.usize(align, "layout align")
        self.require(size > 0, "positive requested allocation layout")
        self.require(align > 0 and align & (align - 1) == 0, "power-of-two alignment")

    def owned(self, pointer, size, align):
        self.require(pointer in self.live, "old pointer exists")
        slot = self.live[pointer]
        self.require(slot["size"] == size and slot["align"] == align, "original layout matches")
        return slot

    def peaks(self):
        s = self.state
        s["live_slots"] = len(self.live)
        s["peak_live_slots"] = max(s["peak_live_slots"], len(self.live))
        for name, live in (("peak_total_live", "total_live"), ("new_peak_bytes", "new_live_bytes"),
                           ("product_new_peak_bytes", "product_new_live_bytes")):
            s[name] = max(s[name], s[live])

    def apply(self, event):
        s = self.state
        self.require(set(event) == EVENT_FIELDS, "exact original allocator event fields")
        for key in EVENT_FIELDS - {"observer"}:
            self.usize(event[key], "event " + key)
        operation, pointer, result = event["operation"], event["pointer"], event["result"]
        size, requested, align, observer = event["size"], event["requested"], event["align"], event["observer"]
        self.valid_layout(size, align)
        self.require(type(observer) is bool, "observer is a boolean")
        self.require(operation in (1, 2, 3, 4), "known original allocator operation")
        s["raw_events"] += 1
        if operation in (1, 2):
            self.require(pointer == 0 and requested == size, "allocation request identity")
            s["alloc_calls"] += 1
            s["zeroed_calls"] += operation == 2
            s["requested_alloc_bytes"] += size
            if observer:
                s["observer_alloc_calls"] += 1
                s["observer_requested_bytes"] += size
            if result == 0:
                s["failed_allocs"] += 1
                return
            self.require(result > 0 and result % align == 0 and result not in self.live, "new allocation result is aligned and unique")
            self.live[result] = dict(pointer=result, size=size, align=align, epoch=1, observer=observer, state=1)
            s["total_live"] += size
            s["successful_alloc_bytes"] += size
            s["new_live_bytes"] += size
            if not observer:
                s["product_new_live_bytes"] += size
            self.peaks()
            return
        slot = self.owned(pointer, size, align)
        if operation == 3:
            self.require(result == 0 and requested == 0, "free operation carries no result allocation")
            del self.live[pointer]
            s["dealloc_calls"] += 1
            s["freed_bytes"] += size
            s["total_live"] -= size
            if slot["epoch"] == 1:
                s["new_live_bytes"] -= size
                if not slot["observer"]:
                    s["product_new_live_bytes"] -= size
            else:
                s["preexisting_freed_bytes"] += size
            s["live_slots"] = len(self.live)
            return
        self.require(requested > 0, "realloc requested nonzero size")
        s["realloc_calls"] += 1
        s["requested_realloc_bytes"] += requested
        if observer:
            s["observer_requested_bytes"] += requested
        if result == 0:
            s["failed_reallocs"] += 1
            return
        self.require(result > 0 and result % align == 0, "successful realloc result is aligned non-null usize")
        self.require(result == pointer or result not in self.live, "realloc new address does not alias another live allocation")
        del self.live[pointer]
        moved = dict(slot, pointer=result, size=requested)
        self.live[result] = moved
        change = requested - size
        s["total_live"] += change
        if slot["epoch"] == 1:
            s["new_live_bytes"] += change
            if not slot["observer"]:
                s["product_new_live_bytes"] += change
        elif change >= 0:
            s["preexisting_realloc_growth"] += change
        else:
            s["preexisting_realloc_shrink"] -= change
        self.peaks()

    def capacity(self):
        self.require(self.state["peak_live_slots"] <= LEDGER_CAPACITY, "all replayed live inventories fit the frozen ledger capacity")

    def compare(self, observed):
        self.require(set(observed) == set(self.state), "exact snapshot fields")
        for key, value in self.state.items():
            self.usize(observed[key], "snapshot " + key)
            self.usize(value, "recomputed " + key)
            self.require(observed[key] == value, f"snapshot {observed.get('raw_events')} {key}: observed {observed[key]} expected {value}")


def verify(record):
    complete = record.get("schema") == "session-g.ts-bind.private-error-task-allocation-fixture.v1"
    aborted = record.get("schema") == "session-g.ts-bind.private-error-task-allocation-abort.v1"
    if not complete and not aborted:
        raise AssertionError("Unexpected facet schema")
    trace = record["raw_trace"]
    if trace is None:
        raise AssertionError("Initial inventory and original event trace are mandatory")
    replay = Replay(trace["baseline"])
    events = trace["events"]
    snapshots = [stage["raw"] for stage in record["phases"]] if complete else [record["raw_at_abort"]]
    if any(x["errors"] != 0 for x in snapshots):
        raise AssertionError("Original ledger/trace reported an instrumentation failure; retain as failed evidence")
    limits = [x["raw_events"] for x in snapshots]
    for limit in limits:
        replay.usize(limit, "snapshot event boundary")
    if complete:
        replay.require(limits and limits[0] == 0, "complete first snapshot is the exact epoch boundary")
    replay.require(limits == sorted(limits) and all(0 <= x <= len(events) for x in limits), "ordered complete snapshot boundaries")
    verified_snapshots = []
    for snapshot in snapshots:
        while replay.state["raw_events"] < snapshot["raw_events"]:
            replay.apply(events[replay.state["raw_events"]])
        replay.compare(snapshot)
        verified_snapshots.append(dict(replay.state))
    replay.require(replay.state["raw_events"] == len(events), "no trailing or omitted event rows")
    replay.capacity()
    storage = record["instrumentation_storage"]
    expected_storage = {"ledger_static_bytes", "lock_static_bytes", "observer_tls_payload_bytes_per_initialized_thread", "ledger_slot_capacity", "ledger_slot_bytes", "trace_event_capacity", "trace_event_bytes", "trace_heap_capacity_bytes", "initial_snapshot_capacity", "initial_snapshot_slot_bytes", "initial_snapshot_heap_capacity_bytes", "trace_buffer_pointer", "initial_snapshot_buffer_pointer"}
    replay.require(set(storage) == expected_storage, "exact original instrumentation payload fields")
    for key, value in storage.items():
        replay.usize(value, "storage " + key)
    replay.require(storage["ledger_slot_capacity"] == LEDGER_CAPACITY and storage["trace_event_capacity"] == EVENT_CAPACITY, "frozen ledger/event capacities")
    replay.require(storage["ledger_slot_bytes"] > 0 and storage["trace_event_bytes"] > 0 and storage["initial_snapshot_slot_bytes"] == storage["ledger_slot_bytes"], "actual nonzero original element sizes")
    replay.require(storage["trace_heap_capacity_bytes"] == storage["trace_event_capacity"] * storage["trace_event_bytes"], "trace heap capacity times actual element size")
    replay.require(storage["initial_snapshot_heap_capacity_bytes"] == storage["initial_snapshot_capacity"] * storage["initial_snapshot_slot_bytes"], "initial inventory heap capacity times actual element size")
    replay.require(0 < storage["initial_snapshot_capacity"] <= LEDGER_CAPACITY, "bounded initial inventory capacity")
    replay.require(storage["ledger_static_bytes"] >= LEDGER_CAPACITY * storage["ledger_slot_bytes"] and storage["lock_static_bytes"] > 0 and storage["observer_tls_payload_bytes_per_initialized_thread"] > 0, "nonempty instrument bookkeeping payload declarations")
    replay.require(storage["trace_buffer_pointer"] != storage["initial_snapshot_buffer_pointer"], "instrument buffer allocations are distinct")
    for prefix in ("trace", "initial_snapshot"):
        pointer = storage[prefix + "_buffer_pointer"]
        baseline = next((x for x in trace["baseline"] if x["pointer"] == pointer), None)
        replay.require(baseline is not None, "instrument heap buffer present in initial inventory")
        replay.require(baseline["size"] == storage[prefix + "_heap_capacity_bytes"], "instrument heap capacity is actual original request")
        replay.require(pointer in replay.live and replay.live[pointer] == baseline, "instrument buffer retains original layout and preexisting lineage through finish")
    replay.require(storage["trace_event_capacity"] >= len(events), "event capacity not exceeded")
    replay.require(storage["initial_snapshot_capacity"] >= len(trace["baseline"]), "initial inventory capacity not exceeded")
    if complete:
        replay.usize(record["instrument_ledger_capacity"], "declared ledger capacity")
        replay.require(record["instrument_ledger_capacity"] == LEDGER_CAPACITY, "fixture and ledger capacity agree")
        for tid in record["worker_tids"]:
            replay.usize(tid, "worker OS tid")
            replay.require(0 < tid <= (1 << 31) - 1, "positive original Linux pid_t")
        for key in ("engine_callbacks_entered", "private_error_task_callbacks_completed"):
            replay.usize(record[key], key)
        replay.require(record["instrument_valid"] is True and record["allocator_system_layouts_unchanged"] is True, "declared instrument guards true")
        replay.require(len(record["worker_tids"]) == 4 and len(set(record["worker_tids"])) == 4, "four distinct original worker tids")
        replay.require(record["worker_tids_absent_after_stop"] is True, "original worker exit guard completed")
        replay.require(record["engine_callbacks_entered"] == 4 and record["private_error_task_callbacks_completed"] == 4, "four private error callbacks completed")
        replay.require(replay.state["observer_alloc_calls"] == 0 and replay.state["observer_requested_bytes"] == 0, "private facet made no in-epoch observer allocation")
        replay.require(record["candidate_accepted"] is False, "facet is not product acceptance")
        names = [x["name"] for x in record["phases"]]
        replay.require(names == ["before-runtime-construction", "runtime-constructed", "bound-no-queue", "four-workers-at-entry-gate", "four-private-error-task-callbacks-complete-retained", "replies-delivered-tasks-released", "owners-dropped-four-worker-tids-gone"], "frozen complete phase roster")
    else:
        replay.require(record["complete"] is False and record["worker_exit_verified"] is False, "aborted prefix claims neither completion nor worker exit")
    residual = [dict(x) for x in replay.live.values() if x["epoch"] == 1]
    return {"scope": "independent private error-task allocator arithmetic only; outer Git/ELF/compiler gates remain necessary",
            "complete": complete, "aborted_prefix": aborted, "assertions_exercised": replay.checks,
            "raw_event_rows": len(events), "initial_live_allocations": len(trace["baseline"]),
            "recomputed_final": replay.state, "verified_phase_snapshots": verified_snapshots, "epoch_residuals": residual,
            "valid_query_or_cross_node_claim": False, "candidate_accepted": False}


def self_check():
    initial = [dict(pointer=4096, size=1024, align=8, epoch=0, observer=False, state=1)]
    x = Replay(initial)
    def event(op, pointer, result, size, requested, observer=False):
        return dict(operation=op, pointer=pointer, result=result, size=size, requested=requested, align=8, observer=observer)
    x.apply(event(3, 4096, 0, 1024, 0))
    x.apply(event(2, 0, 8192, 1024, 1024))
    assert x.state["total_live"] == 1024 and x.state["new_live_bytes"] == 1024
    assert x.state["preexisting_freed_bytes"] == 1024 and x.state["zeroed_calls"] == 1
    x.apply(event(4, 8192, 0, 1024, 2048))
    assert x.state["failed_reallocs"] == 1 and x.live[8192]["size"] == 1024
    x.apply(event(4, 8192, 12288, 1024, 2048, True))
    assert x.state["product_new_live_bytes"] == 2048 and x.live[12288]["observer"] is False
    x.apply(event(3, 12288, 0, 2048, 0, True))
    assert x.state["product_new_live_bytes"] == 0 and x.state["new_peak_bytes"] == 2048
    y = Replay(initial)
    y.apply(event(4, 4096, 4096, 1024, 512))
    assert y.state["preexisting_realloc_shrink"] == 512 and y.state["new_live_bytes"] == 0
    mismatched = copy.deepcopy(y.state); mismatched["new_live_bytes"] = 1
    try:
        y.compare(mismatched)
    except AssertionError:
        pass
    else:
        raise AssertionError("Corrupt snapshot accepted")
    return {"self_check": "passed", "synthetic_only": True, "raw_product_results_read": False,
            "assertions_exercised": x.checks + y.checks, "candidate_accepted": False}


def synthetic_complete():
    """Pure model: no product process, allocation or timing observation."""
    trace_bytes, initial_bytes = EVENT_CAPACITY * 56, 256 * 48
    baseline = [dict(pointer=p, size=n, align=8, epoch=0, observer=False, state=1)
                for p, n in ((4096, 1024), (0x100000, trace_bytes), (0x400000, initial_bytes))]
    replay, events = Replay(baseline), []
    snapshots = [dict(replay.state)]
    def apply(op, pointer, result, size, requested):
        value = dict(operation=op, pointer=pointer, result=result, size=size, requested=requested, align=8, observer=False)
        events.append(value); replay.apply(value)
    apply(1, 0, 8192, 64, 64)
    apply(4, 4096, 4096, 1024, 2048)
    snapshots.append(dict(replay.state))
    apply(2, 0, 0, 32, 32)
    snapshots.append(dict(replay.state))
    apply(4, 8192, 0, 64, 128)
    apply(4, 8192, 16384, 64, 128)
    snapshots.append(dict(replay.state))
    apply(3, 4096, 0, 2048, 0)
    snapshots.append(dict(replay.state))
    apply(4, 16384, 16384, 128, 64)
    apply(3, 16384, 0, 64, 0)
    snapshots.append(dict(replay.state))
    snapshots.append(dict(replay.state))
    names = ["before-runtime-construction", "runtime-constructed", "bound-no-queue", "four-workers-at-entry-gate", "four-private-error-task-callbacks-complete-retained", "replies-delivered-tasks-released", "owners-dropped-four-worker-tids-gone"]
    return {"schema": "session-g.ts-bind.private-error-task-allocation-fixture.v1",
        "raw_trace": {"baseline": baseline, "events": events},
        "phases": [{"name": name, "raw": snapshot} for name, snapshot in zip(names, snapshots)],
        "instrumentation_storage": {"ledger_static_bytes": LEDGER_CAPACITY * 48 + 512,
            "lock_static_bytes": 1, "observer_tls_payload_bytes_per_initialized_thread": 1,
            "ledger_slot_capacity": LEDGER_CAPACITY, "ledger_slot_bytes": 48,
            "trace_event_capacity": EVENT_CAPACITY, "trace_event_bytes": 56,
            "trace_heap_capacity_bytes": trace_bytes, "initial_snapshot_capacity": 256,
            "initial_snapshot_slot_bytes": 48, "initial_snapshot_heap_capacity_bytes": initial_bytes,
            "trace_buffer_pointer": 0x100000, "initial_snapshot_buffer_pointer": 0x400000},
        "instrument_ledger_capacity": LEDGER_CAPACITY, "instrument_valid": True,
        "allocator_system_layouts_unchanged": True, "worker_tids": [11, 12, 13, 14],
        "worker_tids_absent_after_stop": True, "engine_callbacks_entered": 4,
        "private_error_task_callbacks_completed": 4, "candidate_accepted": False}


def full_self_check():
    old = self_check()
    record = synthetic_complete()
    complete = verify(record)
    aborted = {"schema": "session-g.ts-bind.private-error-task-allocation-abort.v1",
        "complete": False, "worker_exit_verified": False,
        "raw_trace": copy.deepcopy(record["raw_trace"]),
        "instrumentation_storage": copy.deepcopy(record["instrumentation_storage"]),
        "raw_at_abort": dict(record["phases"][-1]["raw"])}
    abort = verify(aborted)
    negative_names = []
    def reject(name, changed):
        try:
            verify(changed)
        except (AssertionError, KeyError, TypeError):
            negative_names.append(name)
        else:
            raise AssertionError("Invalid synthetic record accepted: " + name)
    def mutate(name, apply):
        changed = copy.deepcopy(record); apply(changed); reject(name, changed)
    mutate("negative-realloc-result", lambda x: x["raw_trace"]["events"][4].update(result=-8))
    mutate("boolean-request-size", lambda x: x["raw_trace"]["events"][0].update(requested=True))
    mutate("out-of-usize-address", lambda x: x["raw_trace"]["events"][0].update(result=1 << 64))
    mutate("misaligned-success-address", lambda x: x["raw_trace"]["events"][0].update(result=8193))
    mutate("integer-baseline-observer", lambda x: x["raw_trace"]["baseline"][0].update(observer=0))
    mutate("float-snapshot-index", lambda x: x["phases"][1]["raw"].update(raw_events=2.0))
    mutate("boolean-snapshot-counter", lambda x: x["phases"][0]["raw"].update(alloc_calls=False))
    mutate("nonzero-first-snapshot", lambda x: x["phases"][0].update(raw=dict(x["phases"][1]["raw"])))
    mutate("wrong-ledger-capacity", lambda x: x["instrumentation_storage"].update(ledger_slot_capacity=LEDGER_CAPACITY - 1))
    mutate("wrong-trace-capacity", lambda x: x["instrumentation_storage"].update(trace_event_capacity=EVENT_CAPACITY - 1))
    mutate("wrong-element-size-product", lambda x: x["instrumentation_storage"].update(trace_event_bytes=57))
    mutate("fixture-ledger-capacity-mismatch", lambda x: x.update(instrument_ledger_capacity=LEDGER_CAPACITY - 1))
    changed = copy.deepcopy(record)
    slot = changed["raw_trace"]["baseline"][1]
    changed["raw_trace"]["events"].append(dict(operation=3, pointer=slot["pointer"], result=0, size=slot["size"], requested=0, align=8, observer=False))
    replay = Replay(changed["raw_trace"]["baseline"])
    for event in changed["raw_trace"]["events"]: replay.apply(event)
    changed["phases"][-1]["raw"] = dict(replay.state)
    reject("instrument-buffer-freed-before-finish", changed)
    for field in ("complete", "worker_exit_verified"):
        changed = copy.deepcopy(aborted); changed[field] = True; reject("abort-claims-" + field, changed)
    mutate("instrument-error-bit", lambda x: x["phases"][-1]["raw"].update(errors=1))
    mutate("trailing-unaccounted-events", lambda x: x["raw_trace"]["events"].append(dict(x["raw_trace"]["events"][0])))
    oversized = Replay([])
    oversized.state["peak_live_slots"] = LEDGER_CAPACITY + 1
    try:
        oversized.capacity()
    except AssertionError:
        negative_names.append("peak-inventory-capacity-guard-unit")
    else:
        raise AssertionError("Impossible oversized inventory accepted")
    return {"self_check": "passed", "synthetic_only": True, "raw_product_results_read": False,
        "counter_model_assertions": old["assertions_exercised"],
        "complete_model_assertions": complete["assertions_exercised"],
        "abort_model_assertions": abort["assertions_exercised"],
        "negative_models_rejected": negative_names, "candidate_accepted": False}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--log", type=Path, action="append", help="repeat for unchanged original stdout and stderr")
    inputs.add_argument("--self-check", action="store_true")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    if args.output.exists():
        raise SystemExit("Refusing to overwrite a review")
    result = {"input_logs": []}
    try:
        if args.self_check:
            result.update(full_self_check())
        else:
            originals = []
            for path in args.log:
                raw = path.read_bytes()
                result["input_logs"].append({"path": str(path), "bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()})
                originals.append(raw)
            records = []
            for raw in originals:
                for line in raw.decode().splitlines():
                    for marker in ("TS_BIND_ALL_THREADS ", "TS_BIND_ALL_THREADS_ABORT "):
                        at = line.find(marker)
                        if at >= 0:
                            records.append(json.loads(line[at + len(marker):]))
            if len(records) != 1:
                raise AssertionError(f"Need one original result or abort record across all logs, got {len(records)}")
            result.update(verify(records[0]))
        result["audit_verified"] = True
    except Exception as error:
        result.update(audit_verified=False, error=repr(error), candidate_accepted=False)
    result["verifier_sha256"] = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({k:v for k,v in result.items() if k not in ("epoch_residuals", "recomputed_final", "verified_phase_snapshots")}))
    if not result["audit_verified"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
