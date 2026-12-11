#!/usr/bin/env python3
"""Independently replay one private error-task allocator trace, without product execution."""
import argparse
import copy
import hashlib
import json
from pathlib import Path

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
            self.require(slot["state"] == 1 and slot["epoch"] == 0, "baseline is original live inventory")
            self.valid_layout(slot["size"], slot["align"])
            pointer = slot["pointer"]
            self.require(pointer > 0 and pointer not in self.live, "unique non-null baseline pointer")
            self.live[pointer] = dict(slot)
        initial = sum(slot["size"] for slot in self.live.values())
        self.state = {k: 0 for k in COUNTERS}
        self.state.update(epoch=1, raw_events=0, start_total_live=initial, total_live=initial,
                          peak_total_live=initial, live_slots=len(self.live), peak_live_slots=len(self.live), errors=0)

    def require(self, value, message):
        self.checks += 1
        if not value:
            raise AssertionError(message)

    def valid_layout(self, size, align):
        self.require(isinstance(size, int) and size > 0, "positive requested allocation layout")
        self.require(isinstance(align, int) and align > 0 and align & (align - 1) == 0, "power-of-two alignment")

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
        operation, pointer, result = event["operation"], event["pointer"], event["result"]
        size, requested, align, observer = event["size"], event["requested"], event["align"], event["observer"]
        self.valid_layout(size, align)
        self.require(isinstance(observer, bool), "observer is a boolean")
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
            self.require(result > 0 and result not in self.live, "new allocation result is unique")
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

    def compare(self, observed):
        self.require(set(observed) == set(self.state), "exact snapshot fields")
        for key, value in self.state.items():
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
    replay.require(limits == sorted(limits) and all(0 <= x <= len(events) for x in limits), "ordered complete snapshot boundaries")
    for snapshot in snapshots:
        while replay.state["raw_events"] < snapshot["raw_events"]:
            replay.apply(events[replay.state["raw_events"]])
        replay.compare(snapshot)
    replay.require(replay.state["raw_events"] == len(events), "no trailing or omitted event rows")
    storage = record["instrumentation_storage"]
    for prefix in ("trace", "initial_snapshot"):
        pointer = storage[prefix + "_buffer_pointer"]
        baseline = next((x for x in trace["baseline"] if x["pointer"] == pointer), None)
        replay.require(baseline is not None, "instrument heap buffer present in initial inventory")
        replay.require(baseline["size"] == storage[prefix + "_heap_capacity_bytes"], "instrument heap capacity is actual original request")
    replay.require(storage["trace_event_capacity"] >= len(events), "event capacity not exceeded")
    replay.require(storage["initial_snapshot_capacity"] >= len(trace["baseline"]), "initial inventory capacity not exceeded")
    if complete:
        replay.require(record["instrument_valid"] is True and record["allocator_system_layouts_unchanged"] is True, "declared instrument guards true")
        replay.require(len(record["worker_tids"]) == 4 and len(set(record["worker_tids"])) == 4, "four distinct original worker tids")
        replay.require(record["worker_tids_absent_after_stop"] is True, "original worker exit guard completed")
        replay.require(record["engine_callbacks_entered"] == 4 and record["private_error_task_callbacks_completed"] == 4, "four private error callbacks completed")
        replay.require(replay.state["observer_alloc_calls"] == 0 and replay.state["observer_requested_bytes"] == 0, "private facet made no in-epoch observer allocation")
        replay.require(record["candidate_accepted"] is False, "facet is not product acceptance")
        names = [x["name"] for x in record["phases"]]
        replay.require(names == ["before-runtime-construction", "runtime-constructed", "bound-no-queue", "four-workers-at-entry-gate", "four-private-error-task-callbacks-complete-retained", "replies-delivered-tasks-released", "owners-dropped-four-worker-tids-gone"], "frozen complete phase roster")
    residual = [dict(x) for x in replay.live.values() if x["epoch"] == 1]
    return {"scope": "independent private error-task allocator arithmetic only; outer Git/ELF/compiler gates remain necessary",
            "complete": complete, "aborted_prefix": aborted, "assertions_exercised": replay.checks,
            "raw_event_rows": len(events), "initial_live_allocations": len(trace["baseline"]),
            "recomputed_final": replay.state, "epoch_residuals": residual,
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--log", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--self-check", action="store_true")
    args = parser.parse_args()
    if args.output.exists():
        raise SystemExit("Refusing to overwrite a review")
    result = {}
    try:
        if args.self_check:
            result = self_check()
        else:
            if args.log is None:
                raise AssertionError("--log required")
            raw = args.log.read_bytes()
            records = []
            for line in raw.decode(errors="replace").splitlines():
                for marker in ("TS_BIND_ALL_THREADS ", "TS_BIND_ALL_THREADS_ABORT "):
                    at = line.find(marker)
                    if at >= 0:
                        records.append(json.loads(line[at + len(marker):]))
            if len(records) != 1:
                raise AssertionError(f"Need one original result or abort record, got {len(records)}")
            result = verify(records[0])
            result["input_log"] = {"path": str(args.log), "bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()}
        result["audit_verified"] = True
    except Exception as error:
        result.update(audit_verified=False, error=repr(error), candidate_accepted=False)
    result["verifier_sha256"] = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({k:v for k,v in result.items() if k not in ("epoch_residuals", "recomputed_final")}))
    if not result["audit_verified"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
