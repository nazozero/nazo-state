#!/usr/bin/env python3
"""Finite-state liveness audit for budgeted expiry selection across calls.

This models ideal atomic object actions, not a Rust heap implementation or a
weak-memory execution. Every index is exact. Each cleaner action is one bounded
call, after which a writer may publish before the next cleaner call.

The target is a continuously present, unchanged expired record A. B is the hot
slot. A lasso with a cleaner edge repeated infinitely often witnesses failure
despite unbounded cleaner service. The negative witness also contains a writer
edge, so both actors receive infinitely many steps.

Default JSON output is relative to this script. Only Python's stdlib is used.
"""

from __future__ import annotations

import argparse
from collections import deque
from dataclasses import dataclass
import json
from pathlib import Path


CUTOFF = 2
A_DEADLINE = 1
B_DUE = 0
B_FUTURE = 3


@dataclass(frozen=True, slots=True)
class State:
    a_present: bool
    b_deadline: int | None
    cursor: int  # 0 -> A, 1 -> B; ignored by exact-min policy.


@dataclass(frozen=True, slots=True)
class Case:
    name: str
    policy: str
    writer_deadline: int


def initial(case: Case) -> State:
    return State(True, B_DUE, 1 if case.policy == "round_robin" else 0)


def describe(state: State) -> dict:
    records = {}
    if state.a_present:
        records["A"] = A_DEADLINE
    if state.b_deadline is not None:
        records["B"] = state.b_deadline
    return {
        "records": records,
        "cursor": "A" if state.cursor == 0 else "B",
        "stable_target_outstanding": state.a_present,
        "due_count": sum(d <= CUTOFF for d in records.values()),
    }


def successors(case: Case, state: State):
    if not state.a_present:
        # The goal is absorbing for this audit: no writer ever mutates A.
        return

    changed = State(state.a_present, case.writer_deadline, state.cursor)
    assert changed.a_present == state.a_present
    yield changed, {
        "actor": "writer",
        "action": "publish_B",
        "published_deadline": case.writer_deadline,
        "writer_now": CUTOFF,
        "replaces_present_B": state.b_deadline is not None,
    }

    if case.policy == "exact_min":
        if state.b_deadline is not None and state.b_deadline <= CUTOFF:
            # In these cases B's only due deadline is 0 < A's deadline 1.
            assert state.b_deadline < A_DEADLINE
            changed = State(True, None, state.cursor)
            removed = "B"
        else:
            changed = State(False, state.b_deadline, state.cursor)
            removed = "A"
        yield changed, {
            "actor": "cleaner", "action": "exact_pop_min_due", "removed": removed,
            "cutoff": CUTOFF,
        }
    elif case.policy == "round_robin":
        if state.cursor == 0:
            changed = State(False, state.b_deadline, 1)
            removed = "A"
        else:
            due = state.b_deadline is not None and state.b_deadline <= CUTOFF
            changed = State(True, None if due else state.b_deadline, 0)
            removed = "B" if due else None
        yield changed, {
            "actor": "cleaner", "action": "visit_next_slot", "removed": removed,
            "visited": "A" if state.cursor == 0 else "B", "cutoff": CUTOFF,
        }
    else:
        raise ValueError(case.policy)


def graph(case: Case):
    states = [initial(case)]
    ids = {states[0]: 0}
    adjacency: list[list[dict]] = [[]]
    parents: dict[int, tuple[int, dict]] = {}
    todo = deque([0])
    while todo:
        sid = todo.popleft()
        for new, action in successors(case, states[sid]):
            if new not in ids:
                ids[new] = len(states)
                states.append(new)
                adjacency.append([])
                todo.append(ids[new])
            nid = ids[new]
            edge = {"from": sid, "to": nid, **action}
            adjacency[sid].append(edge)
            if nid != 0 and nid not in parents:
                parents[nid] = (sid, edge)
    return states, adjacency, parents


def prefix_to(sid: int, parents: dict[int, tuple[int, dict]]) -> list[dict]:
    result = []
    while sid != 0:
        sid, edge = parents[sid]
        result.append(edge)
    result.reverse()
    return result


def lasso(states: list[State], adjacency: list[list[dict]], parents,
          required_actors: tuple[str, ...]) -> dict | None:
    bits = {"cleaner": 1, "writer": 2}
    required = sum(bits[a] for a in required_actors)
    best = None
    for entry, state in enumerate(states):
        if not state.a_present:
            continue
        # BFS in (state, observed-actor-mask) finds a shortest nonempty return
        # to this entry with the required actor participation.
        start = (entry, 0)
        todo = deque([start])
        seen = {start}
        paths = {start: []}
        cycle = None
        while todo and cycle is None:
            current, mask = todo.popleft()
            for edge in adjacency[current]:
                target = edge["to"]
                if not states[target].a_present:
                    continue
                new_mask = mask | bits[edge["actor"]]
                path = paths[(current, mask)] + [edge]
                if target == entry and new_mask & required == required:
                    cycle = path
                    break
                key = (target, new_mask)
                if key not in seen:
                    seen.add(key)
                    paths[key] = path
                    todo.append(key)
        if cycle is not None:
            prefix = prefix_to(entry, parents)
            candidate = {
                "entry_state": entry,
                "prefix": prefix,
                "cycle": cycle,
                "cycle_actors": sorted({edge["actor"] for edge in cycle}),
                "target_A_unchanged_and_due_throughout": True,
            }
            score = (len(prefix) + len(cycle), len(prefix), entry)
            if best is None or score < best[0]:
                best = (score, candidate)
    return None if best is None else best[1]


def cleaner_bound(states, adjacency, bound: int) -> dict:
    """Check the exact finite bound with arbitrary zero-cost writer steps."""
    todo = deque([(0, 0)])
    seen = {(0, 0)}
    paths = {(0, 0): []}
    while todo:
        sid, count = todo.popleft()
        if not states[sid].a_present:
            continue
        if count >= bound:
            return {"bound": bound, "verified": False, "trace": paths[(sid, count)]}
        for edge in adjacency[sid]:
            target = (edge["to"], count + (edge["actor"] == "cleaner"))
            if target not in seen:
                seen.add(target)
                paths[target] = paths[(sid, count)] + [edge]
                todo.append(target)
    return {"bound": bound, "verified": True, "extended_states_checked": len(seen)}


def run(case: Case) -> dict:
    states, adjacency, parents = graph(case)
    bad_lasso = lasso(states, adjacency, parents, ("cleaner",))
    both_actors_lasso = lasso(states, adjacency, parents, ("cleaner", "writer"))
    return {
        "case": case.name,
        "selection_policy": case.policy,
        "new_B_deadline": case.writer_deadline,
        "states_reached": len(states),
        "transitions": sum(map(len, adjacency)),
        "maximum_present_records": max(len(describe(s)["records"]) for s in states),
        "graph": {
            "initial_state": 0,
            "states": [{"id": i, **describe(s)} for i, s in enumerate(states)],
            "edges": [e for edges in adjacency for e in edges],
        },
        "starvation_lasso_with_unbounded_cleaner_service": bad_lasso,
        "starvation_lasso_with_both_actors_served": both_actors_lasso,
        "target_deleted_within_two_cleaner_actions": cleaner_bound(states, adjacency, 2),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path,
                        default=Path(__file__).resolve().parents[1] / "results" / "fairness-model.json")
    args = parser.parse_args()
    cases = [
        Case("budget_calls_exact_min_allows_new_due_records", "exact_min", B_DUE),
        Case("exact_min_forbids_new_due_records_at_fixed_cutoff", "exact_min", B_FUTURE),
        Case("round_robin_keeps_cursor_across_budget_calls", "round_robin", B_DUE),
    ]
    results = [run(case) for case in cases]
    expected = [
        results[0]["starvation_lasso_with_both_actors_served"] is not None,
        not results[0]["target_deleted_within_two_cleaner_actions"]["verified"],
        *[r["starvation_lasso_with_unbounded_cleaner_service"] is None for r in results[1:]],
        *[r["target_deleted_within_two_cleaner_actions"]["verified"] for r in results[1:]],
    ]
    artifact = {
        "schema": 1,
        "audit_date": "2026-11-29",
        "status": "all_expected_results_observed" if all(expected) else "unexpected_result",
        "model": "finite_state_ideal_atomic_expiry_objects_across_budget_call_boundaries",
        "cutoff": CUTOFF,
        "writer_now": CUTOFF,
        "clock_assumption": "constant or nondecreasing; no clock rollback is needed",
        "stable_target": "A remains present with deadline 1 until cleaner removes it; writer never changes A",
        "fairness": "Counterexample cycle serves both actors; positive checks require only infinitely many cleaner actions, not strong fairness of item choices.",
        "index": "Exact current-record priority order; no obsolete heap entries or stale metadata",
        "cost_unit": "one ideal atomic writer publication or one cleaner object action; not CPU time",
        "limitations": [
            "Negative case requires writers to install new due records into the selection index between cleaner budget calls.",
            "It does not apply to a cleaner-private heap whose writers only update records/dirty notifications and do not update the installed heap.",
            "It does not apply to a whole eager sweep that retains the maintenance lock and excludes intervening writer heap updates.",
            "It does not prove the Nazo-State baseline starves; allowing past absolute deadlines only makes this admission policy relevant.",
            "The positive no-new-due control has fixed cutoff 2; moving the cutoff can create new due obligations.",
            "The round-robin control assumes fixed slots and a cursor retained across calls.",
            "B is logically deleted and reinserted; address/generation reuse, stale-reference safety, allocation, lock waits, destructors, transactions, durability, and Rust memory ordering are not modeled.",
            "A finite lasso is an infinite-execution witness; positive finite-state checks are distinct from the accompanying general ranking proofs.",
            "These are known scheduling/control patterns, not an originality claim.",
        ],
        "results": results,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(artifact, indent=2) + "\n")
    for result in results:
        witness = result["starvation_lasso_with_both_actors_served"]
        verdict = f"lasso length {len(witness['cycle'])}" if witness else "no cleaner-progress starvation lasso"
        print(f"{result['case']}: {result['states_reached']} states, {result['transitions']} transitions; {verdict}")
    return 0 if all(expected) else 1


if __name__ == "__main__":
    raise SystemExit(main())
