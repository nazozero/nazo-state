#!/usr/bin/env python3
"""Independent bounded SC controls for native-lifetime/LIFETIME_CUTS.md.

No unsafe native code executes here. Allocation identities are mathematical
integers, not a claim to model Rust provenance or weak-memory executions.
"""

from __future__ import annotations

import argparse
from collections import deque
from dataclasses import dataclass, replace
import itertools
import json
from pathlib import Path


VIEWS = ((0, 1), (1, 2), (2, 3))
BIRTHS = ((0, 1), (2,), (3,))
EMPTY = ("empty", -1)


def history_to(parent, state, final=None):
    labels = [] if final is None else [final]
    while parent[state] is not None:
        state, label = parent[state]
        labels.append(label)
    return list(reversed(labels))


def support_families(depth=4, capacity=3):
    histories = comparisons = 0

    def visit(history, born, next_id, remaining):
        nonlocal histories, comparisons
        if remaining == 0:
            histories += 1
            for k, cut in enumerate(history):
                earlier = set().union(*born[: k + 1])
                for later in history[k:]:
                    comparisons += 1
                    assert set(later) & earlier <= set(cut)
            return
        last = history[-1]
        for count in range(len(last) + 1):
            for keep in itertools.combinations(last, count):
                for fresh_count in (0, 1):
                    if len(keep) + fresh_count > capacity:
                        continue
                    fresh = (next_id,) if fresh_count else ()
                    visit(history + (keep + fresh,), born + (fresh,),
                          next_id + fresh_count, remaining - 1)

    visit(((0, 1),), ((0, 1),), 2, depth)
    # Deliberately permit resurrection of a previously absent old identity.
    old, cut, later = {0}, {1}, {0, 1}
    assert not later & old <= cut
    return {
        "history_length": depth + 1,
        "maximum_native_entries_per_view": capacity,
        "histories": histories,
        "prefix_support_comparisons": comparisons,
        "violations": 0,
        "resurrection_negative_control": {
            "old_candidate": 0, "cut_support": [1],
            "unknown_successor_support": [0, 1],
            "uncovered_old_identity": 0,
        },
    }


@dataclass(frozen=True)
class Reader:
    pc: int = 0
    sampled: int = -1
    confirmed: int = -1
    selected: int = -1


@dataclass(frozen=True)
class AccessState:
    writer: int
    readers: tuple[Reader, ...]
    slots: tuple[tuple[str, int], ...]
    collector: int = 0
    cut: int = -1
    marked: frozenset[int] = frozenset()
    root_marked: frozenset[int] = frozenset()
    freed_entries: frozenset[int] = frozenset()
    freed_views: frozenset[int] = frozenset()


def access_violation(s):
    if set(VIEWS[s.writer]) & s.freed_entries:
        return "a current-view entry was freed"
    for i, reader in enumerate(s.readers):
        if reader.pc in (3, 4):
            if reader.confirmed in s.freed_views:
                return f"reader {i} has Root permission to a freed view"
            if set(VIEWS[reader.confirmed]) & s.freed_entries:
                return f"reader {i} has Root permission to a freed native entry"
        if reader.pc in (5, 6) and reader.selected in s.freed_entries:
            return f"reader {i} has Entry permission to a freed native entry"
    return None


def access_successors(s, validate, root_cover, cut_cover):
    if s.writer < len(VIEWS) - 1:
        yield f"publish v{s.writer + 1}", replace(s, writer=s.writer + 1)

    for i, reader in enumerate(s.readers):
        pc = reader.pc
        if pc == 7:
            continue
        readers, slots = list(s.readers), list(s.slots)
        if pc == 0:
            readers[i] = replace(reader, pc=1, sampled=s.writer)
            label = f"R{i}: sample v{s.writer}"
        elif pc == 1:
            slots[i] = ("root", reader.sampled)
            readers[i] = replace(reader, pc=2)
            label = f"R{i}: announce Root(v{reader.sampled})"
        elif pc == 2:
            if validate and reader.sampled != s.writer:
                # This bounded attempt fails, clears, and ends. Retry is just a
                # new acquisition attempt; no dereference occurs on this branch.
                readers[i] = replace(reader, pc=7)
                slots[i] = EMPTY
                label = f"R{i}: validation mismatch; abandon without access"
            else:
                confirmed = s.writer if validate else reader.sampled
                readers[i] = replace(reader, pc=3, confirmed=confirmed)
                label = f"R{i}: grant Root(v{confirmed})"
        elif pc == 3:
            # Key lookup itself accesses native storage. Whole-root coverage
            # must already hold here, before the Entry certificate is stored.
            obj = VIEWS[reader.confirmed][0]
            readers[i] = replace(reader, pc=4, selected=obj)
            label = f"R{i}: lookup selects entry {obj}"
        elif pc == 4:
            slots[i] = ("entry", reader.selected)
            readers[i] = replace(reader, pc=5)
            label = f"R{i}: same-slot Root -> Entry({reader.selected})"
        elif pc == 5:
            readers[i] = replace(reader, pc=6)
            label = f"R{i}: native use {reader.selected}"
        else:
            readers[i] = replace(reader, pc=7)
            slots[i] = EMPTY
            label = f"R{i}: final use ended; clear"
        yield label, replace(s, readers=tuple(readers), slots=tuple(slots))

    n = len(s.readers)
    if s.collector == 0:
        # Abstracts the separately justified HP acquisition + predecessor cut.
        # This model explores every possible position of that valid cut among
        # publications. The chain ownership model below handles non-atomic
        # pin/cut timing and repeated cuts independently.
        marked = frozenset(VIEWS[s.writer]) if cut_cover else frozenset()
        yield f"C: protect/cut v{s.writer}; retain its support", replace(
            s, collector=1, cut=s.writer, marked=marked)
    elif s.collector <= n:
        i = s.collector - 1
        kind, identity = s.slots[i]
        marked, root_marked = set(s.marked), set(s.root_marked)
        if kind == "entry":
            marked.add(identity)
        elif kind == "root" and identity < s.cut:
            root_marked.add(identity)
            if root_cover:
                marked.update(VIEWS[identity])
        yield f"C: scan R{i} -> {kind}({identity})", replace(
            s, collector=s.collector + 1, marked=frozenset(marked),
            root_marked=frozenset(root_marked))
    elif s.collector == n + 1:
        candidates = set().union(*BIRTHS[:s.cut]) if s.cut > 0 else set()
        # The actual prototype leaves birth owners inside retained Root Views.
        # They are not independently extracted or destroyed during this pass.
        retained_births = set().union(*(BIRTHS[p] for p in s.root_marked))
        freed_entries = candidates - s.marked - retained_births
        freed_views = set(range(s.cut)) - s.root_marked
        yield f"C: reclaim entries {sorted(freed_entries)}, views {sorted(freed_views)}", replace(
            s, collector=n + 2, freed_entries=frozenset(freed_entries),
            freed_views=frozenset(freed_views))


def check_access(readers=2, *, validate=True, root_cover=True, cut_cover=True):
    initial = AccessState(0, (Reader(),) * readers, (EMPTY,) * readers)
    queue = deque([initial])
    parent = {initial: None}
    transitions = terminals = 0
    while queue:
        s = queue.popleft()
        terminal = (s.writer == 2 and s.collector == readers + 2
                    and all(r.pc == 7 for r in s.readers))
        terminals += terminal
        for label, nxt in access_successors(s, validate, root_cover, cut_cover):
            transitions += 1
            violation = access_violation(nxt)
            if violation:
                return {"states": len(parent), "transitions": transitions,
                        "violations": 1, "violation": violation,
                        "witness": history_to(parent, s, label)}
            if nxt not in parent:
                parent[nxt] = (s, label)
                queue.append(nxt)
        assert len(parent) < 2_000_000, "finite-model budget exceeded"
    return {"states": len(parent), "transitions": transitions,
            "terminal_states": terminals, "violations": 0,
            "reader_slots": readers, "publications": 2,
            "native_values": 4, "semantics": "one-attempt SC acquisitions"}


@dataclass(frozen=True)
class ChainState:
    root: int = 0
    # -2 = private/unpublished, -1 = null. Root ids are 0, 1, 2.
    previous: tuple[int, ...] = (-1, -2, -2)
    # Writer stages: 0 unprepared, 1 prepared, 2 success, 3 conflict.
    writers: tuple[tuple[int, int], ...] = ((0, -1), (0, -1))
    collector: int = 0
    pinned: int = -1
    held: frozenset[int] = frozenset()
    published: frozenset[int] = frozenset({0})


def chain_violation(s):
    reached, p = set(), s.root
    while p != -1:
        if p < 0 or p in reached:
            return "current ownership chain is malformed or cyclic"
        reached.add(p)
        p = s.previous[p]
    if reached & s.held:
        return "a published view has two destruction responsibilities"
    if reached | s.held != s.published:
        return "collector-discoverable retirement partition is incomplete"
    return None


def chain_successors(s, post_cas_enqueue=False):
    for i, (pc, expected) in enumerate(s.writers):
        writers, prev = list(s.writers), list(s.previous)
        identity = i + 1
        if pc == 0:
            writers[i] = (1, s.root)
            yield f"W{i}: protect expected v{s.root}; prepare private v{identity}", replace(
                s, writers=tuple(writers))
        elif pc == 1:
            if s.root == expected:
                prev[identity] = -1 if post_cas_enqueue else expected
                writers[i] = (2, expected)
                yield f"W{i}: CAS succeeds; may now pause indefinitely", replace(
                    s, root=identity, previous=tuple(prev), writers=tuple(writers),
                    published=s.published | {identity})
            else:
                writers[i] = (3, expected)
                yield f"W{i}: CAS conflicts; private prev transfers no ownership", replace(
                    s, writers=tuple(writers))
    if s.collector < 4:
        if s.collector % 2 == 0:
            yield f"C: pin current v{s.root}", replace(
                s, collector=s.collector + 1, pinned=s.root)
        else:
            prev, held = list(s.previous), set(s.held)
            p, prev[s.pinned] = prev[s.pinned], -1
            detached = []
            while p != -1:
                assert p not in held and p not in detached
                detached.append(p)
                held.add(p)
                p = prev[p]
            yield f"C: cut below v{s.pinned}; detach {detached}", replace(
                s, collector=s.collector + 1, previous=tuple(prev),
                held=frozenset(held), pinned=-1)


def check_chains(post_cas_enqueue=False):
    initial = ChainState()
    queue = deque([initial])
    parent = {initial: None}
    transitions = terminals = conflicts = 0
    while queue:
        s = queue.popleft()
        terminal = s.collector == 4 and all(p >= 2 for p, _ in s.writers)
        terminals += terminal
        conflicts += terminal and any(p == 3 for p, _ in s.writers)
        for label, nxt in chain_successors(s, post_cas_enqueue):
            transitions += 1
            violation = chain_violation(nxt)
            if violation:
                return {"states": len(parent), "transitions": transitions,
                        "violations": 1, "violation": violation,
                        "witness": history_to(parent, s, label)}
            if nxt not in parent:
                parent[nxt] = (s, label)
                queue.append(nxt)
    return {"states": len(parent), "transitions": transitions,
            "terminal_states": terminals, "terminal_conflict_states": conflicts,
            "violations": 0, "writers": 2, "cuts": 2,
            "retirement_rule": "only current-chain previous links own their suffix"}


def split_slot_witness():
    # A root removed before collection still grants access to object 0.
    root_slot, entry_slot = 0, None
    marked = set()
    trace = ["R: valid Root(old) covers entry 0; old is already retired"]
    if entry_slot is not None:
        marked.add(entry_slot)
    trace.append("C: scan entry_slot -> Empty")
    entry_slot = 0
    trace.append("R: announce Entry(0) in a DIFFERENT slot")
    root_slot = None
    trace.append("R: clear original Root slot")
    if root_slot is not None:
        marked.add(0)
    trace.append("C: scan root_slot -> Empty")
    assert entry_slot == 0 and 0 not in marked
    trace.append("C: frees entry 0 despite continuing Entry permission")
    return {"violation": "two individually atomic slots lose a moving root", "witness": trace}


def provenance_witness():
    first_sample = {"address": 4096, "allocation": "retired A"}
    confirming_sample = {"address": 4096, "allocation": "fresh B"}
    assert first_sample["address"] == confirming_sample["address"]
    assert first_sample["allocation"] != confirming_sample["allocation"]
    return {
        "first_sample": first_sample,
        "between_samples": ["A removed and freed", "B allocated at same address",
                            "B published", "reader announces address 4096"],
        "confirming_sample": confirming_sample,
        "comparison_succeeds": True,
        "permitted_guard_source": "confirming sample B",
        "rejected_guard_source": "first sample A",
        "scope": "identity/provenance distinction, not a Rust model checker",
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    positive = check_access()
    assert positive["violations"] == 0
    chains = check_chains()
    assert chains["violations"] == 0
    negative = {
        "omit_validation": check_access(1, validate=False),
        "omit_root_native_cover": check_access(1, root_cover=False),
        "omit_cut_native_cover": check_access(1, cut_cover=False),
        "post_CAS_enqueue_gap": check_chains(post_cas_enqueue=True),
    }
    negative["post_CAS_enqueue_gap"]["scope"] = (
        "Breaks this construction's current-chain/collector-known partition. "
        "A different algorithm may keep the old owner privately in the paused "
        "writer; this witness does not prove that general CAS-then-enqueue "
        "algorithms lose ownership or are unsafe."
    )
    assert all(case["violations"] == 1 for case in negative.values())
    report = {
        "model": "independent bounded SC and support-set model",
        "not_claimed": ["Rust weak-memory verification", "Miri execution",
                        "hardware experiment", "worldwide novelty"],
        "support_families": support_families(),
        "acquisition_projection_collection": positive,
        "two_writers_two_cuts": chains,
        "negative_mutations": negative,
        "split_slot_transfer_negative": split_slot_witness(),
        "same_address_provenance_control": provenance_witness(),
    }
    encoded = json.dumps(report, indent=2) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(encoded)
    print(encoded, end="")


if __name__ == "__main__":
    main()
