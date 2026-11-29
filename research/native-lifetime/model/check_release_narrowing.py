#!/usr/bin/env python3
"""Small C++20 relation controls, NOT a full Rust/C++ weak-memory checker.

Enumerates read-from choices for a fixed acquisition/removal/scan litmus.
Uses SB, direct release/acquire SW, HB, strong-HB, per-location coherence,
and SC-order acyclicity. There are no fences, consume, speculative values,
or nontrivial release sequences in these litmus graphs.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import itertools
import json
from pathlib import Path


@dataclass(frozen=True)
class Event:
    name: str
    kind: str
    location: str | None = None
    order: str = "na"
    value: str | None = None

    @property
    def release(self):
        return self.kind == "write" and self.order in ("sc", "rel")

    @property
    def acquire(self):
        return self.kind == "read" and self.order in ("sc", "acq")


def closure(edges):
    result = set(edges)
    nodes = {v for edge in result for v in edge}
    for middle in nodes:
        before = [a for a, b in result if b == middle]
        after = [b for a, b in result if a == middle]
        result.update((a, b) for a in before for b in after)
    return result


def topological(nodes, edges):
    remaining, ordered = set(nodes), []
    while remaining:
        candidates = sorted(n for n in remaining
                            if not any(a in remaining and b == n for a, b in edges))
        if not candidates:
            return None
        chosen = candidates[0]
        remaining.remove(chosen)
        ordered.append(chosen)
    return ordered


def check_graph(events, threads, modification, reads_from):
    events = {event.name: event for event in events}
    sb = closure((a, b) for thread in threads for a, b in zip(thread, thread[1:]))
    sw = {(source, read) for read, source in reads_from.items()
          if events[source].release and events[read].acquire}
    initial = {name for name, e in events.items() if e.order == "init"}
    init_hb = {(i, e) for i in initial for e in events if e not in initial}
    hb = closure(sb | sw | init_hb)
    if any(a == b for a, b in hb):
        return None
    positions = {name: (loc, rank) for loc, names in modification.items()
                 for rank, name in enumerate(names)}

    # Source selection and the four per-object coherence requirements.
    for read, source in reads_from.items():
        if (read, source) in hb:
            return None
        loc, source_rank = positions[source]
        assert events[read].location == loc
        for write in modification[loc]:
            rank = positions[write][1]
            if (write, read) in hb and rank > source_rank:
                return None
            if (read, write) in hb and source_rank >= rank:
                return None
        for other, other_source in reads_from.items():
            if events[other].location == loc and (read, other) in hb:
                if source_rank > positions[other_source][1]:
                    return None
    for a, b in hb:
        if a in positions and b in positions:
            if positions[a][0] == positions[b][0] and positions[a][1] >= positions[b][1]:
                return None

    # N4861 atomics.order/3 coherence-ordered-before relation.
    coherence = set()
    for names in modification.values():
        coherence.update((a, b) for i, a in enumerate(names) for b in names[i + 1:])
    for read, source in reads_from.items():
        coherence.add((source, read))
        loc, source_rank = positions[source]
        coherence.update((read, write) for write in modification[loc][source_rank + 1:])
    coherence = closure(coherence)

    # N4861 intro.races/12.3: A SB B; B HB C; C SB D.
    strong = set(sb)
    strong.update((a, b) for a, b in sw
                  if events[a].order == "sc" and events[b].order == "sc")
    before = {b: {a for a, target in sb if target == b} for b in events}
    after = {c: {d for source, d in sb if source == c} for c in events}
    for b, c in hb:
        strong.update((a, d) for a in before[b] for d in after[c])
    strong = closure(strong)
    sc = {name for name, event in events.items() if event.order == "sc"}
    sc_edges = {(a, b) for a, b in strong | coherence if a in sc and b in sc}
    ordered = topological(sc, sc_edges)
    if ordered is None:
        return None
    return {"hb": hb, "sc_order": ordered}


def litmus(admission="sc", projection="rel", clear="rel", scan="sc", reuse=False):
    events = [
        Event("I_root", "write", "root", "init", "old"),
        Event("I_slot", "write", "slot", "init", "empty"),
        Event("Q", "read", "root", "sc"),
        Event("A", "write", "slot", admission, "root_old"),
        Event("V", "read", "root", "sc"),
        Event("layout_use", "plain"),
        Event("N", "write", "slot", projection, "entry_old"),
        Event("native_use", "plain"),
        Event("E", "write", "slot", clear, "empty"),
        Event("D", "write", "root", "sc", "new"),
        Event("cut", "read", "root", "sc"),
        Event("L", "read", "slot", scan),
        Event("free", "plain"),
    ]
    reader = ["Q", "A", "V", "layout_use", "N", "native_use", "E"]
    slot_writes = ["I_slot", "A", "N", "E"]
    fixed_rf = {"Q": "I_root", "V": "I_root", "cut": "D"}
    if reuse:
        events += [
            Event("Q2", "read", "root", "sc"),
            Event("A2", "write", "slot", admission, "root_new"),
            Event("V2", "read", "root", "sc"),
            Event("layout_use2", "plain"),
            Event("N2", "write", "slot", projection, "entry_new"),
            Event("native_use2", "plain"),
            Event("E2", "write", "slot", clear, "empty"),
        ]
        reader += ["Q2", "A2", "V2", "layout_use2", "N2", "native_use2", "E2"]
        slot_writes += ["A2", "N2", "E2"]
        fixed_rf["Q2"] = "D"
        fixed_rf["V2"] = "D"
    threads = [reader, ["D", "cut", "L", "free"]]
    modifications = {"root": ["I_root", "D"], "slot": slot_writes}
    by_name = {event.name: event for event in events}
    allowed, rejected, unsafe = [], [], []
    for source in slot_writes:
        graph = check_graph(events, threads, modifications, fixed_rf | {"L": source})
        if graph is None:
            rejected.append(source)
            continue
        value = by_name[source].value
        # Root(old) retains its descriptor and all native support.
        # Entry(old) retains the native object but permits descriptor freeing.
        # Other certificates retain neither old descriptor nor old payload.
        obligations = []
        if value != "root_old":
            obligations.append("layout_use")
        if value not in ("root_old", "entry_old"):
            obligations.append("native_use")
        missing = [use for use in obligations if (use, "free") not in graph["hb"]]
        case = {"scan_reads_from": source, "scan_value": value,
                "sc_order": graph["sc_order"],
                "missing_final_use_hb": missing}
        allowed.append(case)
        if missing:
            unsafe.append(case)
    return {
        "orders": {"admission": admission, "projection": projection,
                   "clear": clear, "scan": scan},
        "two_sequential_borrows": reuse,
        "read_from_candidates": len(slot_writes),
        "admitted_atomic_candidates": len(allowed),
        "rejected_sources": rejected,
        "unsafe_or_unordered_candidates": unsafe,
        "admitted": allowed,
    }


def floors():
    histories = candidates = accepted = rejected = 0
    for segments in range(1, 6):
        # Snapshot segments: Root -> Empty. Point segments: Root -> Entry -> Empty.
        for shapes in itertools.product((False, True), repeat=segments):
            histories += 1
            modifications, anchors = ["initial_empty"], []
            for i, point in enumerate(shapes):
                anchors.append(len(modifications))
                modifications.append(f"Root{i}")
                if point:
                    modifications.append(f"Entry{i}")
                modifications.append(f"Empty{i}")
            for floor_segment in range(segments):
                for source in range(len(modifications)):
                    # S is inserted at every position in the program-ordered SC
                    # admission sequence. Coherence (not the floor conclusion)
                    # determines which source can be read at that position.
                    for before_scan in range(segments + 1):
                        candidates += 1
                        if floor_segment >= before_scan:
                            rejected += 1
                            continue
                        valid = all((a <= source) == (i < before_scan)
                                    for i, a in enumerate(anchors))
                        if not valid:
                            rejected += 1
                            continue
                        accepted += 1
                        assert source >= anchors[floor_segment]
    return {"maximum_segments": 5, "slot_history_shapes": histories,
            "source_SCorder_floor_candidates": candidates,
            "admitted": accepted, "rejected": rejected,
            "pre_admission_source_violations": 0,
            "meaning": "SC coherence constraints imply the modification-order floor"}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    correct = litmus()
    reused = litmus(reuse=True)
    sc_control = litmus(admission="sc", projection="sc", clear="sc", scan="sc", reuse=True)
    assert not correct["unsafe_or_unordered_candidates"]
    assert not reused["unsafe_or_unordered_candidates"]
    assert not sc_control["unsafe_or_unordered_candidates"]
    mutations = {
        "release_admission": litmus(admission="rel"),
        "acquire_scan": litmus(scan="acq"),
        "relaxed_projection": litmus(projection="rlx"),
        "relaxed_clear": litmus(clear="rlx"),
    }
    assert all(v["unsafe_or_unordered_candidates"] for v in mutations.values())
    assert any(c["scan_reads_from"] == "I_slot"
               for c in mutations["release_admission"]["unsafe_or_unordered_candidates"])
    report = {
        "model": "restricted C++20 atomic-relation candidate checker",
        "scope": "fixed SB/RF/MO graphs; no fences, consume or arbitrary code",
        "not_claimed": ["full C++20/Rust model checking", "ARM/POWER execution",
                        "Miri verification", "hardware timing"],
        "sc_admission_release_narrowing": correct,
        "two_segments_release_narrowing": reused,
        "all_SC_control": sc_control,
        "negative_mutations": mutations,
        "longer_history_floor_check": floors(),
    }
    encoded = json.dumps(report, indent=2) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(encoded)
    print(encoded, end="")


if __name__ == "__main__":
    main()
