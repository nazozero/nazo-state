#!/usr/bin/env python3
"""Finite-state checks of the private-heap phase proposal in NEXT_QUESTIONS.md.

Model-author experiment, not an independent review, Rust memory-model check or
Lean proof. Only N=1,2 and the fixed deadline classes below are enumerated.
Pauses/call boundaries have no state transition: every cursor, residual snapshot
and pending installation survives them. Writers may run between any cleaner
microsteps, including leaf-unlock and heap installation.
"""

from __future__ import annotations

import argparse
from collections import deque
from dataclasses import asdict, dataclass, replace
from hashlib import sha256
from itertools import product
import json
from pathlib import Path
import sys


DUE, FUTURE, NEVER = 1, 3, 9
DEADLINES = (DUE, FUTURE, NEVER)
CUTOFF, RAISED_CUTOFF = 2, 4


@dataclass(frozen=True, slots=True)
class State:
    actual: tuple[int, ...]
    lower: tuple[int, ...]
    heap: tuple[int, ...]
    dirty: int
    cursor: int = 0
    snapshot: int = 0
    pending_slot: int = -1
    pending_key: int = NEVER
    pending_kind: str = ""
    cutoff: int = CUTOFF
    dirty_repairs: int = 0
    root_repairs: int = 0
    captures: int = 0
    owed: int = 0
    done: bool = False


@dataclass(frozen=True, slots=True)
class Case:
    name: str
    n: int
    words: tuple[int, ...]
    variant: str = "correct"
    protected: int = 0
    writer_deadlines: tuple[int, ...] = DEADLINES


def updated(values: tuple[int, ...], slot: int, value: int) -> tuple[int, ...]:
    return values[:slot] + (value,) + values[slot + 1 :]


def own_steps(state: State) -> int:
    """Captures, leaf steps, installs and final check; writer/clock steps excluded."""
    return (
        state.captures
        + 2 * (state.dirty_repairs + state.root_repairs)
        - int(state.pending_slot >= 0)
        + int(state.done)
    )


def violation(case: Case, state: State) -> str | None:
    for slot, (actual, lower, heap) in enumerate(
        zip(state.actual, state.lower, state.heap)
    ):
        if lower > actual:
            return "local_lower_bound"
        pending = state.pending_slot == slot and state.pending_key <= lower
        if not (state.dirty & (1 << slot) or heap <= lower or pending):
            return "coverage_lost"
    if state.captures > len(case.words):
        return "word_capture_bound"
    if state.dirty_repairs + state.root_repairs > case.n:
        return "leaf_action_bound"
    if own_steps(state) > len(case.words) + 2 * case.n + 1:
        return "cleaner_microstep_bound"
    if state.done and state.owed:
        return "stable_initial_due_not_removed"
    return None


def needs_pending_witness(state: State) -> bool:
    return any(
        not (state.dirty & (1 << slot))
        and state.heap[slot] > state.lower[slot]
        and state.pending_slot == slot
        and state.pending_key <= state.lower[slot] <= state.actual[slot]
        for slot in range(len(state.actual))
    )


def leaf_step(case: Case, state: State, slot: int, kind: str) -> State:
    """One ideal leaf critical section, then release; installation is separate."""
    actual = state.actual[slot]
    normalize = not (case.variant == "dirty_not_normalized" and kind == "dirty")
    remove = normalize and actual != NEVER and actual <= state.cutoff
    captured = NEVER if remove else actual
    return replace(
        state,
        actual=updated(state.actual, slot, captured),
        lower=updated(state.lower, slot, captured),
        dirty=state.dirty & ~(1 << slot),
        snapshot=state.snapshot & ~(1 << slot) if kind == "dirty" else state.snapshot,
        pending_slot=slot,
        pending_key=captured,
        pending_kind=kind,
        dirty_repairs=state.dirty_repairs + int(kind == "dirty"),
        root_repairs=state.root_repairs + int(kind == "root"),
        owed=state.owed & ~(1 << slot) if remove else state.owed,
    )


def transitions(case: Case, state: State):
    if state.done:
        return

    # Cleaner selection is deterministic for equal installed keys. The proof does
    # not need that tie policy, but enumeration checks this concrete finite policy.
    if state.pending_slot >= 0:
        slot, key, kind = state.pending_slot, state.pending_key, state.pending_kind
        next_state = replace(
            state,
            heap=updated(state.heap, slot, key),
            pending_slot=-1,
            pending_key=NEVER,
            pending_kind="",
        )
        if case.variant == "reset_cursor":
            next_state = replace(next_state, cursor=0, snapshot=0)
        yield {"actor": "cleaner", "action": "install", "slot": slot, "from": kind}, next_state
    elif state.snapshot:
        slot = (state.snapshot & -state.snapshot).bit_length() - 1
        yield {"actor": "cleaner", "action": "dirty_leaf", "slot": slot}, leaf_step(
            case, state, slot, "dirty"
        )
    elif state.cursor < len(case.words):
        word = state.cursor
        yield {"actor": "cleaner", "action": "capture", "word": word}, replace(
            state,
            cursor=word + 1,
            snapshot=state.dirty & case.words[word],
            captures=state.captures + 1,
        )
    else:
        slot = min(range(case.n), key=lambda i: (state.heap[i], i))
        if state.heap[slot] != NEVER and state.heap[slot] <= state.cutoff:
            yield {"actor": "cleaner", "action": "root_leaf", "slot": slot}, leaf_step(
                case, state, slot, "root"
            )
        else:
            yield {"actor": "cleaner", "action": "finish"}, replace(state, done=True)

    # A writer is one ideal leaf-locked update. It can run in the clear/install
    # window. No writer sets a cursor, changes residual snapshots or clears bits.
    for slot in range(case.n):
        if case.protected & (1 << slot):
            continue
        for deadline in case.writer_deadlines:
            lowering = deadline < state.lower[slot]
            next_state = replace(
                state,
                actual=updated(state.actual, slot, deadline),
                lower=updated(state.lower, slot, min(deadline, state.lower[slot])),
                dirty=state.dirty | (1 << slot) if lowering else state.dirty,
                heap=updated(state.heap, slot, deadline)
                if case.variant == "writer_changes_heap"
                else state.heap,
                # Assignment represents replacement, even at the same deadline.
                # That invalidates this original incarnation's stability premise.
                # Ghost-only changes are retained while an obligation is active.
                owed=state.owed & ~(1 << slot),
            )
            if next_state != state:
                yield {
                    "actor": "writer",
                    "action": "assign",
                    "slot": slot,
                    "deadline": deadline,
                }, next_state
    if case.variant == "raise_cutoff" and state.cutoff == CUTOFF:
        yield {"actor": "environment", "action": "raise_cutoff"}, replace(
            state, cutoff=RAISED_CUTOFF
        )


def all_valid_initial_states(case: Case) -> list[State]:
    # Exhaust all 28 single-slot quiescent tuples in the declared three-class
    # domain: L<=D and (Q or H<=L). Cartesian products give 28**N states.
    options = [
        (d, lower, heap, dirty)
        for d, lower, heap, dirty in product(DEADLINES, DEADLINES, DEADLINES, (0, 1))
        if lower <= d and (dirty or heap <= lower)
    ]
    states = []
    for slots in product(options, repeat=case.n):
        states.append(
            State(
                actual=tuple(slot[0] for slot in slots),
                lower=tuple(slot[1] for slot in slots),
                heap=tuple(slot[2] for slot in slots),
                dirty=sum(slot[3] << i for i, slot in enumerate(slots)),
                owed=sum(int(slot[0] <= CUTOFF) << i for i, slot in enumerate(slots)),
            )
        )
    return states


def trace_to(state: State, parents: dict[State, tuple[State | None, dict | None]]):
    path = []
    while True:
        previous, action = parents[state]
        path.append({"action": action, "state": asdict(state), "cleaner_own_steps": own_steps(state)})
        if previous is None:
            break
        state = previous
    return list(reversed(path))


def explore(case: Case, initials: list[State], max_states: int) -> dict:
    parents = {state: (None, None) for state in initials}
    ids = {state: i for i, state in enumerate(parents)}
    queue = deque(parents)
    digest = sha256()
    edges = 0
    result = {
        "case": asdict(case),
        "initial_states": len(initials),
        "status": "incomplete",
        "domain": list(DEADLINES),
        "abstract_action_bound": len(case.words) + case.n + 1,
        "split_microstep_bound": len(case.words) + 2 * case.n + 1,
    }
    for state in initials:
        assert violation(case, state) is None, (case, state)
    while queue:
        state = queue.popleft()
        for action, successor in transitions(case, state):
            edges += 1
            if successor not in parents:
                parents[successor] = (state, action)
                ids[successor] = len(ids)
                queue.append(successor)
            digest.update(
                json.dumps([ids[state], action, ids[successor]], sort_keys=True).encode() + b"\n"
            )
            failure = violation(case, successor)
            if failure:
                result.update(
                    status="counterexample",
                    violation=failure,
                    shortest_trace=trace_to(successor, parents),
                )
                queue.clear()
                break
            if len(parents) > max_states:
                result.update(status="state_limit_reached_incomplete", state_limit=max_states)
                queue.clear()
                break
    if result["status"] == "incomplete":
        result["status"] = "exhausted_no_counterexample"
    result.update(
        states_reached=len(parents),
        transitions_examined=edges,
        # Count all reached states, including the first violating successor in
        # a negative control. No bound-violating state is silently excluded.
        completed_phase_states=sum(state.done for state in parents),
        completed_phases_with_new_due_remaining=sum(
            state.done and any(d != NEVER and d <= state.cutoff for d in state.actual)
            for state in parents
        ),
        completed_phases_with_dirty_remaining=sum(
            state.done and bool(state.dirty) for state in parents
        ),
        states_requiring_pending_snapshot_witness=sum(
            needs_pending_witness(state) for state in parents
        ),
        max_dirty_repairs=max(state.dirty_repairs for state in parents),
        max_root_repairs=max(state.root_repairs for state in parents),
        max_total_leaf_repairs=max(
            state.dirty_repairs + state.root_repairs for state in parents
        ),
        max_word_captures=max(state.captures for state in parents),
        max_cleaner_microsteps=max(own_steps(state) for state in parents),
        graph_transition_digest_sha256=digest.hexdigest(),
    )
    return result


def control_projection(state: State) -> dict:
    # These are ghost verification counters, not data read by the modeled
    # algorithm. Removing them exposes a pumpable operational cycle.
    result = asdict(state)
    for key in ("dirty_repairs", "root_repairs", "captures"):
        del result[key]
    return result


def checked_lasso(case: Case, initial: State, requests: list[dict]) -> dict:
    state = initial
    trace = [{"action": None, "state": asdict(state)}]
    for request in requests:
        matches = [
            (action, successor)
            for action, successor in transitions(case, state)
            if all(action.get(key) == value for key, value in request.items())
        ]
        assert len(matches) == 1, (case.name, request, matches)
        action, state = matches[0]
        trace.append({"action": action, "state": asdict(state)})
    assert control_projection(initial) == control_projection(state)
    assert not state.done
    actors = {item["action"]["actor"] for item in trace[1:]}
    assert actors == {"cleaner", "writer"}
    return {
        "case": asdict(case),
        "status": "checked_repeatable_control_cycle",
        "projection_excludes_only_ghost_counters": ["dirty_repairs", "root_repairs", "captures"],
        "stable_target_slots_remaining": [i for i in range(case.n) if state.owed & (1 << i)],
        "counter_increments_per_cycle": {
            "dirty_repairs": state.dirty_repairs - initial.dirty_repairs,
            "root_repairs": state.root_repairs - initial.root_repairs,
            "word_captures": state.captures - initial.captures,
            "cleaner_microsteps": own_steps(state) - own_steps(initial),
        },
        "trace": trace,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--max-states", type=int, default=250_000)
    parser.add_argument(
        "--output",
        type=Path,
        default=Path(__file__).resolve().parent.parent / "results" / "phase-inventory.json",
    )
    args = parser.parse_args()
    positives = [
        Case("N1_one_word_all_valid_initial_states", 1, (1,)),
        Case("N2_shared_word_all_valid_initial_states", 2, (3,)),
        Case("N2_separate_words_all_valid_initial_states", 2, (1, 2)),
    ]
    results = []
    for case in positives:
        result = explore(case, all_valid_initial_states(case), args.max_states)
        results.append(result)
        print(case.name, result["status"], result["states_reached"], result["transitions_examined"], flush=True)

    negatives = [
        (
            Case("dirty_step_does_not_normalize", 1, (1,), "dirty_not_normalized", protected=1),
            State((DUE,), (DUE,), (NEVER,), 1, owed=1),
            "leaf_action_bound",
        ),
        (
            Case("cutoff_changes_within_phase", 1, (1,), "raise_cutoff", protected=1),
            State((FUTURE,), (FUTURE,), (NEVER,), 1),
            "leaf_action_bound",
        ),
        (
            Case(
                "writer_can_install_heap_keys", 1, (1,), "writer_changes_heap",
                writer_deadlines=(DUE,),
            ),
            State((DUE,), (DUE,), (DUE,), 0, cursor=1, captures=1, owed=1),
            "leaf_action_bound",
        ),
        (
            Case("call_resume_resets_word_cursor", 2, (3,), "reset_cursor", protected=2),
            State((DUE, DUE), (DUE, DUE), (NEVER, NEVER), 3, owed=2),
            "word_capture_bound",
        ),
    ]
    negative_results = []
    for case, initial, expected in negatives:
        result = explore(case, [initial], args.max_states)
        result["expected_violation"] = expected
        negative_results.append(result)
        print(case.name, result["status"], result.get("violation"), flush=True)

    lassos = [
        checked_lasso(
            Case("reset_cursor_starves_stable_slot_1", 2, (3,), "reset_cursor", protected=2),
            State((DUE, DUE), (DUE, DUE), (NEVER, NEVER), 3, owed=2),
            [
                {"action": "capture"},
                {"action": "dirty_leaf", "slot": 0},
                {"action": "install", "slot": 0},
                {"actor": "writer", "slot": 0, "deadline": DUE},
            ],
        ),
        checked_lasso(
            Case(
                "writer_heap_install_has_unbounded_root_inventory", 1, (1,),
                "writer_changes_heap", writer_deadlines=(DUE,),
            ),
            State((DUE,), (DUE,), (DUE,), 1, cursor=1, captures=1),
            [
                {"action": "root_leaf", "slot": 0},
                {"action": "install", "slot": 0},
                {"actor": "writer", "slot": 0, "deadline": DUE},
            ],
        ),
    ]
    passed = all(r["status"] == "exhausted_no_counterexample" for r in results) and all(
        r["status"] == "counterexample" and r.get("violation") == r["expected_violation"]
        for r in negative_results
    )
    output = {
        "schema_version": 1,
        "date": "2026-11-29",
        "scope": "finite SC-style state machine; not Rust memory model, Lean, timing or novelty evidence",
        "source_sha256": sha256(Path(__file__).read_bytes()).hexdigest(),
        "python": sys.version,
        "deadline_classes": {"due": DUE, "future": FUTURE, "never_or_absent": NEVER},
        "fixed_cutoff": CUTOFF,
        "raised_cutoff_negative_control_only": RAISED_CUTOFF,
        "case_inputs_fixed_in_source": True,
        "state_cap_per_case": args.max_states,
        "ineffective_writes_and_pause_self_loops_omitted": True,
        "initial_state_generator": "all per-slot triples L<=D and (Q or H<=L), then Cartesian product",
        "positive_cases": results,
        "negative_cases": negative_results,
        "checked_lassos": lassos,
        "all_expected_outcomes_observed": passed,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(output, indent=2, sort_keys=True) + "\n")
    print("saved", args.output, "all_expected_outcomes_observed=", passed, flush=True)
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
