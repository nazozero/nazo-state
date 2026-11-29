#!/usr/bin/env python3
"""Theory-only C4 ownership model; not a Rust or weak-memory verifier.

Two conditional writers, a Root-to-Entry reader and up to two collector cuts
interleave as abstract operations. Acquisition grants are assumed validated;
their atomic admission proof is a separate input. Views have no birth owners.
"""

from __future__ import annotations

import argparse
from collections import Counter, deque
from dataclasses import dataclass, replace
import json
from pathlib import Path


@dataclass(frozen=True)
class View:
    support: tuple[int, ...]
    previous: int | None
    deaths: tuple[int, ...]


@dataclass(frozen=True)
class Writer:
    # new, pinned, private, armed, CAS success, CAS failure, finished
    phase: int = 0
    expected: int = -1


@dataclass(frozen=True)
class State:
    views: tuple[View | None, ...] = (View((0, 1), None, ()), None, None)
    current: int = 0
    live_views: frozenset[int] = frozenset((0,))
    known: frozenset[int] = frozenset()
    cut_bundle: tuple[int, ...] = ()
    pending: tuple[int, ...] = ()
    batch: tuple[int, ...] = ()
    consumed: frozenset[int] = frozenset()
    live: frozenset[int] = frozenset((0, 1))
    freed: frozenset[int] = frozenset()
    writers: tuple[Writer, ...] = (Writer(), Writer())
    reader: tuple[int, int] = (0, -1)  # new, Root, Entry, finished
    collector_phase: int = 0        # idle, pinned, cut bundle, delivered, scanned, finished
    cut_root: int = -1
    rounds: int = 0


def chain(state):
    result = []
    p = state.current
    while p is not None:
        assert p not in result and p in state.live_views
        result.append(p)
        p = state.views[p].previous
    return result


def root_guards(state):
    roots = {w.expected for w in state.writers if 1 <= w.phase <= 5}
    if state.reader[0] == 1:
        roots.add(state.reader[1])
    if 1 <= state.collector_phase <= 4:
        roots.add(state.cut_root)
    return roots


def ownership_tokens(state):
    tokens = list(state.views[state.current].support)
    for p in chain(state):
        view = state.views[p]
        if view.previous is not None:
            tokens.extend(view.deaths)
    tokens.extend(state.pending)
    tokens.extend(state.cut_bundle)  # atomic cut precedes pending-vector delivery
    tokens.extend(state.batch)  # collector's local RAII destruction work
    for i, writer in enumerate(state.writers):
        if writer.phase in (2, 3, 5):
            tokens.append(2 + i)
    return tokens


def check(state):
    counts = Counter(ownership_tokens(state))
    assert set(counts) == state.live, ("missing/excess token", state, counts)
    assert all(n == 1 for n in counts.values()), ("duplicate token", state, counts)
    current_chain = set(chain(state))
    assert not current_chain & state.known
    assert current_chain | state.known == state.live_views
    required = set(state.views[state.current].support)
    for p in root_guards(state):
        assert p in state.live_views
        required.update(state.views[p].support)
    if state.reader[0] == 2:
        required.add(state.reader[1])
    assert required <= state.live, ("use after free", state, required - state.live)
    assert not state.live & state.freed


def writer_change(state, i, writer, **changes):
    writers = list(state.writers)
    writers[i] = writer
    return replace(state, writers=tuple(writers), **changes)


def steps(state, targets):
    for i, writer in enumerate(state.writers):
        fresh = 2 + i
        if writer.phase == 0:
            yield f"W{i}: acquire current Root", writer_change(
                state, i, Writer(1, state.current))
        elif writer.phase == 1:
            yield f"W{i}: prepare fresh native allocation", writer_change(
                state, i, replace(writer, phase=2), live=state.live | {fresh})
        elif writer.phase == 2:
            yield f"W{i}: arm raw-owner Vec before CAS", writer_change(
                state, i, replace(writer, phase=3))
            yield f"W{i}: private preparation unwinds", writer_change(
                state, i, replace(writer, phase=6),
                live=state.live - {fresh}, freed=state.freed | {fresh})
        elif writer.phase == 3:
            if writer.expected == state.current:
                before = state.views[writer.expected].support
                support = list(before)
                support[targets[i]] = fresh
                views = list(state.views)
                new_root = i + 1
                views[new_root] = View(tuple(support), writer.expected,
                                       tuple(sorted(set(before) - set(support))))
                yield f"W{i}: successful CAS transfers native partition", writer_change(
                    state, i, replace(writer, phase=4), views=tuple(views),
                    current=new_root, live_views=state.live_views | {new_root})
            else:
                yield f"W{i}: CAS conflicts", writer_change(
                    state, i, replace(writer, phase=5))
        elif writer.phase == 4:
            # No access to the new View or native Entry is made here. Either
            # may already be reclaimed while these raw Vec elements remain.
            yield f"W{i}: erase only local Vec metadata and release old Root", writer_change(
                state, i, replace(writer, phase=6))
        elif writer.phase == 5:
            yield f"W{i}: destroy private birth and release old Root", writer_change(
                state, i, replace(writer, phase=6),
                live=state.live - {fresh}, freed=state.freed | {fresh})

    reader_phase, value = state.reader
    if reader_phase == 0:
        yield "reader: acquire current Root", replace(state, reader=(1, state.current))
        yield "reader: no borrow", replace(state, reader=(3, -1))
    elif reader_phase == 1:
        yield "reader: same-slot Root to Entry", replace(
            state, reader=(2, state.views[value].support[0]))
        yield "reader: release Root", replace(state, reader=(3, -1))
    elif reader_phase == 2:
        yield "reader: release Entry", replace(state, reader=(3, -1))

    if state.collector_phase == 0:
        yield "collector: stop scheduled passes", replace(state, collector_phase=5)
        if state.rounds < 2:
            yield "collector: acquire cut Root", replace(
                state, collector_phase=1, cut_root=state.current)
    elif state.collector_phase == 1:
        views = list(state.views)
        root = views[state.cut_root]
        p = root.previous
        views[state.cut_root] = replace(root, previous=None)
        consumed, known = set(state.consumed), set(state.known)
        deaths = []
        if p is not None:
            assert state.cut_root not in consumed
            consumed.add(state.cut_root)
            deaths.extend(root.deaths)
        while p is not None:
            assert p not in known
            known.add(p)
            view = views[p]
            if view.previous is not None:
                assert p not in consumed
                consumed.add(p)
                deaths.extend(view.deaths)
            p = view.previous
        yield "collector: transfer new edge deaths into local cut bundle", replace(
            state, views=tuple(views), known=frozenset(known),
            cut_bundle=tuple(sorted(deaths)), consumed=frozenset(consumed),
            collector_phase=2)
    elif state.collector_phase == 2:
        yield "collector: deliver cut bundle into persistent pending", replace(
            state, pending=tuple(sorted(state.pending + state.cut_bundle)),
            cut_bundle=(), collector_phase=3)
    elif state.collector_phase == 3:
        roots = root_guards(state)
        retained = state.known & roots
        view_deaths = state.known - retained
        held = set()
        for p in retained:
            held.update(state.views[p].support)
        if state.reader[0] == 2:
            held.add(state.reader[1])
        pending = tuple(d for d in state.pending if d in held)
        batch = tuple(d for d in state.pending if d not in held)
        yield "collector: classify pending into retained and local Owners", replace(
            state, known=retained, live_views=state.live_views - view_deaths,
            pending=pending, batch=batch, collector_phase=4)
    elif state.collector_phase == 4:
        yield "collector: restore state, release Root, drop owned batch", replace(
            state, live=state.live - set(state.batch),
            freed=state.freed | set(state.batch), batch=(),
            collector_phase=0, cut_root=-1, rounds=state.rounds + 1)


def trace(parents, state):
    result = []
    while parents[state] is not None:
        state, action = parents[state]
        result.append(action)
    return list(reversed(result))


def explore(targets):
    initial = State()
    parents = {initial: None}
    queue = deque((initial,))
    transitions = terminal = 0
    freed_while_publisher_paused = None
    view_freed_while_publisher_paused = None
    while queue:
        state = queue.popleft()
        check(state)
        for i, writer in enumerate(state.writers):
            if writer.phase == 4:
                if 2 + i in state.freed and freed_while_publisher_paused is None:
                    freed_while_publisher_paused = trace(parents, state)
                if i + 1 not in state.live_views and view_freed_while_publisher_paused is None:
                    view_freed_while_publisher_paused = trace(parents, state)
        if (all(w.phase == 6 for w in state.writers)
                and state.reader[0] == 3 and state.collector_phase == 5):
            # Exclusive Domain drop can enumerate this complete native
            # partition once; historical raw directory/death bytes add no owner.
            tokens = ownership_tokens(state)
            assert len(tokens) == len(set(tokens)) == len(state.live)
            assert set(tokens) == state.live
            terminal += 1
        for action, successor in steps(state, targets):
            transitions += 1
            check(successor)
            if successor not in parents:
                parents[successor] = (state, action)
                queue.append(successor)
    if targets == (0, 0):
        assert freed_while_publisher_paused is not None
    assert view_freed_while_publisher_paused is not None
    return {"writer_key_positions": targets, "states": len(parents),
            "transitions": transitions, "terminal_domain_drops": terminal,
            "violations": 0,
            "new_native_freed_before_success_cleanup": freed_while_publisher_paused,
            "new_view_freed_before_success_cleanup": view_freed_while_publisher_paused}


def run_actions(actions, targets=(0, 0)):
    state = State()
    for requested in actions:
        matching = [s for label, s in steps(state, targets) if label == requested]
        assert len(matching) == 1, (requested, state)
        state = matching[0]
        check(state)
    return state


def rejected(state):
    try:
        check(state)
    except AssertionError:
        return True
    return False


def unwind_batch(raii):
    pending = [0, 1]
    live = set(pending)
    batch, pending = pending, []
    class NativePanic(Exception):
        pass
    try:
        try:
            while batch:
                native = batch.pop(0)
                live.remove(native)
                if native == 0:
                    raise NativePanic()
        finally:
            if raii:
                # Abstract Vec<Owner> unwind cleanup, not a simulation of Rust
                # allocation internals or a promise that a second panic returns.
                while batch:
                    live.remove(batch.pop(0))
            else:
                batch.clear()  # Vec<Descriptor> frees only its own metadata
    except NativePanic:
        pass
    return {"remaining_live": sorted(live), "pending": pending,
            "local_owners": batch}


def boundary_controls():
    # The numbers denote exact allocation identities. Addresses may repeat
    # only after their prior native token has exited Domain ownership.
    published = run_actions([
        "W0: acquire current Root", "W0: prepare fresh native allocation",
        "W0: arm raw-owner Vec before CAS",
        "W0: successful CAS transfers native partition"])
    wrong_raii = Counter(ownership_tokens(published)) + Counter({2: 1})
    assert wrong_raii[2] == 2
    mistaken_unwind = replace(published, live=published.live - {2},
                             freed=published.freed | {2})
    assert rejected(mistaken_unwind)

    conflict = run_actions([
        "W0: acquire current Root", "W0: prepare fresh native allocation",
        "W0: arm raw-owner Vec before CAS", "W1: acquire current Root",
        "W1: prepare fresh native allocation", "W1: arm raw-owner Vec before CAS",
        "W1: successful CAS transfers native partition", "W0: CAS conflicts"], (0, 1))
    false_retirement = replace(conflict, pending=conflict.pending + (0,))
    assert rejected(false_retirement)

    unsafe_unwind, safe_unwind = unwind_batch(False), unwind_batch(True)
    assert unsafe_unwind["remaining_live"] == [1]
    assert not safe_unwind["remaining_live"]

    # Correct cut consumes edge 1 once, and its old metadata survives as bytes.
    old_address = new_address = 16
    historical_death = (0, old_address)
    current_native = (1, new_address)
    correct_drop = [current_native]
    naive_drop = [current_native, historical_death]
    assert len({a for _, a in naive_drop}) != len(naive_drop)

    # Owning return moves one death token to an external owner. Clearing that
    # external owner after caller Drop permits reuse; pending must stay empty.
    pending_before_return = {(0, 16)}
    external = set(pending_before_return)
    pending_after_return = pending_before_return - external
    external.clear()
    current_after_reuse = {(1, 16)}
    assert not pending_after_return and current_after_reuse
    stale_pending = {(0, 16)}
    assert {a for _, a in stale_pending} & {a for _, a in current_after_reuse}

    return {
        "reachable_native_cleanup_after_success_negative": {
            "duplicate_identity": 2, "destruction_responsibilities": wrong_raii[2],
            "consequence": "RAII unwind can destroy a currently published native allocation"},
        "bare_drop_batch_panic_negative": unsafe_unwind,
        "raii_drop_batch_positive": safe_unwind,
        "domain_drop_historical_bytes_negative": {
            "correct_owners": correct_drop, "incorrect_owners": naive_drop,
            "consequence": "consumed old death is not an owner and can alias a fresh address"},
        "owning_return_positive": {"pending": sorted(pending_after_return),
                                  "current_after_caller_drop_and_reuse": sorted(current_after_reuse)},
        "owning_return_retains_death_negative": {
            "stale_pending": sorted(stale_pending),
            "consequence": "stale death can reclaim the new current allocation"},
        "failed_cas_emits_death_negative": {
            "current_support": conflict.views[conflict.current].support,
            "illegitimate_pending": false_retirement.pending,
            "consequence": "current membership and failed-proposal death duplicate ownership"},
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    report = {
        "model": "C4 current-support/edge-death native ownership partition",
        "status": "theory-only independent finite model",
        "scope": ["two writers, each with one conditional publication",
                  "each writer replaces one of two key positions",
                  "one validated reader with optional Root-to-Entry projection",
                  "up to two collector cuts and exclusive final Domain drop",
                  "two initial native identities and one fresh identity per writer",
                  "abstract interleavings, not weak-memory or Rust verification"],
        "schedule_checks": [explore((0, 0)), explore((0, 1))],
        "explicit_boundary_controls": boundary_controls(),
    }
    encoded = json.dumps(report, indent=2) + "\n"
    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(encoded)
    print(encoded, end="")


if __name__ == "__main__":
    main()
