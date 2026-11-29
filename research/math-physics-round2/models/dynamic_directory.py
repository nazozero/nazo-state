#!/usr/bin/env python3
"""Small complete graphs for dynamic-directory expiry obligations.

Model-author experiment, not an independent review, Rust/Lean verification,
implementation, benchmark, or originality claim. All transitions are ideal
atomic actions. Complete finite graphs are saved, including absorbing outcomes.

Models: bidirectional relocation across a physical scan cursor; bounded growth
plus a separately stated unbounded parameter induction; slot reuse with three
different deletion policies; fixed incarnation inventory with atomic resolution.
Inputs are fixed below. No external packages, network, or performance runs.
"""

from __future__ import annotations

import argparse
from collections import deque
from dataclasses import asdict, dataclass, replace
from functools import lru_cache
from hashlib import sha256
import json
from pathlib import Path
import sys


CUTOFF = 2
DUE = 1
FUTURE = 3
STATE_LIMIT = 10_000


class Graph:
    """BFS of all reachable states until transitions define an absorbing state."""

    def __init__(self, initial, transitions):
        self.states = [initial]
        self.ids = {initial: 0}
        self.parents = [None]
        self.edges = []
        queue = deque([0])
        while queue:
            source = queue.popleft()
            for action, successor in transitions(self.states[source]):
                if successor not in self.ids:
                    self.ids[successor] = len(self.states)
                    self.states.append(successor)
                    self.parents.append((source, len(self.edges)))
                    queue.append(self.ids[successor])
                    if len(self.states) > STATE_LIMIT:
                        raise RuntimeError("state limit reached; no complete result")
                self.edges.append(
                    {"from": source, "to": self.ids[successor], "action": action}
                )
        self.adjacency = [[] for _ in self.states]
        for index, edge in enumerate(self.edges):
            self.adjacency[edge["from"]].append(index)

    def trace_to(self, target):
        route = []
        current = target
        while self.parents[current] is not None:
            previous, edge = self.parents[current]
            route.append(edge)
            current = previous
        route.reverse()
        return self.trace_edges(current, route)

    def trace_edges(self, start, edge_indices):
        result = [{"state_id": start, "state": asdict(self.states[start]), "action": None}]
        current = start
        for index in edge_indices:
            edge = self.edges[index]
            assert edge["from"] == current
            current = edge["to"]
            result.append(
                {
                    "state_id": current,
                    "state": asdict(self.states[current]),
                    "action": edge["action"],
                }
            )
        return result

    def first_state_witness(self, predicate):
        for index, state in enumerate(self.states):
            if predicate(state):
                return self.trace_to(index)
        return None

    def first_edge_witness(self, predicate):
        for index, edge in enumerate(self.edges):
            if predicate(self.states[edge["from"]], edge["action"], self.states[edge["to"]]):
                return self.trace_to(edge["from"]) + self.trace_edges(edge["from"], [index])[1:]
        return None

    def data(self):
        return {
            "complete": True,
            "state_count": len(self.states),
            "transition_count": len(self.edges),
            "initial_state_id": 0,
            "nodes": [{"id": i, "state": asdict(s)} for i, s in enumerate(self.states)],
            "edges": self.edges,
        }


def shortest_cycle(graph, allowed_state, required_actions):
    """Return a shortest reachable cycle containing every requested action label."""
    bits = {action: 1 << i for i, action in enumerate(required_actions)}
    complete = (1 << len(bits)) - 1
    best = None
    for start, state in enumerate(graph.states):
        if not allowed_state(state):
            continue
        queue = deque([(start, 0, [])])
        visited = {(start, 0)}
        while queue:
            current, seen, path = queue.popleft()
            for edge_id in graph.adjacency[current]:
                edge = graph.edges[edge_id]
                target = edge["to"]
                if not allowed_state(graph.states[target]):
                    continue
                next_seen = seen | bits.get(edge["action"]["action"], 0)
                route = path + [edge_id]
                if best is not None and len(route) >= len(best[1]):
                    continue
                if target == start and next_seen == complete:
                    best = (start, route)
                    continue
                key = (target, next_seen)
                if key not in visited:
                    visited.add(key)
                    queue.append((target, next_seen, route))
    if best is None:
        return None
    start, route = best
    return {
        "edge_count": len(route),
        "required_action_labels": list(required_actions),
        "reachable_prefix": graph.trace_to(start),
        "cycle": graph.trace_edges(start, route),
        "same_full_state_at_both_ends": True,
    }


@dataclass(frozen=True, slots=True)
class ScanState:
    position: int = 1  # The one fixed, stable, due incarnation A; -1 means removed.
    cursor: int = 0


def scan_transitions(state, relocation):
    if state.position < 0:
        return  # Target completion is absorbing; subsequent unrelated work omitted.
    if state.cursor == 2:
        yield {"actor": "cleaner", "action": "phase_end"}, replace(state, cursor=0)
    else:
        removed = state.position == state.cursor
        successor = ScanState(-1, 0) if removed else replace(state, cursor=state.cursor + 1)
        yield {
            "actor": "cleaner", "action": "scan", "slot": state.cursor,
            "removed_incarnation": "A" if removed else None,
        }, successor
    if relocation:
        yield {
            "actor": "migrator", "action": "relocate",
            "from_slot": state.position, "to_slot": 1 - state.position,
        }, replace(state, position=1 - state.position)


@dataclass(frozen=True, slots=True)
class GrowthState:
    length: int = 1
    cursor: int = 0
    done: bool = False


def growth_transitions(state, cap):
    if state.done:
        return
    if state.cursor < state.length:
        yield {"actor": "cleaner", "action": "scan"}, replace(state, cursor=state.cursor + 1)
    else:
        yield {"actor": "cleaner", "action": "finish"}, replace(state, done=True)
    if cap is None or state.length < cap:
        yield {"actor": "allocator", "action": "append"}, replace(state, length=state.length + 1)


def dag_longest_cleaner_path(graph):
    """Reject cycles, then count the longest cleaner work path to any terminal."""
    indegree = [0] * len(graph.states)
    for edge in graph.edges:
        indegree[edge["to"]] += 1
    queue = deque(i for i, count in enumerate(indegree) if count == 0)
    removed = 0
    while queue:
        current = queue.popleft()
        removed += 1
        for edge_id in graph.adjacency[current]:
            target = graph.edges[edge_id]["to"]
            indegree[target] -= 1
            if indegree[target] == 0:
                queue.append(target)
    if removed != len(graph.states):
        return None

    @lru_cache(None)
    def longest(node):
        return max(
            (
                int(graph.edges[e]["action"]["actor"] == "cleaner")
                + longest(graph.edges[e]["to"])
                for e in graph.adjacency[node]
            ),
            default=0,
        )

    return longest(0)


@dataclass(frozen=True, slots=True)
class ReuseState:
    occupant: int = 1  # 0=empty, 1=old incarnation, 2=new incarnation.
    writer_stage: int = 0  # 0=old present, 1=old retired, 2=one new publication.
    phase: int = 0  # 0=capture, 1=consume, 2=complete.
    token: int = 0  # Ghost identity even for a policy storing only physical slot 0.
    bad_ttl: bool = False
    bad_target_identity: bool = False


def reuse_transitions(state, policy, new_deadline):
    if state.phase == 2:
        return

    def deadline(incarnation):
        return DUE if incarnation == 1 else new_deadline

    if state.phase == 0:
        token = state.occupant if state.occupant and deadline(state.occupant) <= CUTOFF else 0
        yield {
            "actor": "cleaner", "action": "capture", "slot": 0,
            "expected_incarnation": token,
        }, replace(state, phase=1, token=token)
    else:
        remove = bool(state.token and state.occupant)
        if policy in ("current_deadline", "incarnation_and_deadline"):
            remove = remove and deadline(state.occupant) <= CUTOFF
        if policy == "incarnation_and_deadline":
            remove = remove and state.occupant == state.token
        removed = state.occupant if remove else 0
        yield {
            "actor": "cleaner", "action": "consume", "slot": 0,
            "expected_incarnation": state.token, "observed_incarnation": state.occupant,
            "removed_incarnation": removed,
        }, replace(
            state,
            occupant=0 if remove else state.occupant,
            writer_stage=1 if removed == 1 else state.writer_stage,
            phase=2,
            bad_ttl=state.bad_ttl or bool(removed and deadline(removed) > CUTOFF),
            bad_target_identity=state.bad_target_identity or bool(removed and removed != state.token),
        )
    if state.occupant == 1:
        yield {"actor": "writer", "action": "delete_old"}, replace(
            state, occupant=0, writer_stage=1
        )
    if state.writer_stage == 1 and state.occupant == 0:
        yield {
            "actor": "writer", "action": "reuse", "new_incarnation": 2,
            "new_deadline": new_deadline,
        }, replace(state, occupant=2, writer_stage=2)


@dataclass(frozen=True, slots=True)
class InventoryState:
    slots: tuple[int, int] = (1, 2)  # Initial A1/B1; A2 uses fresh identity 3.
    cursor: int = 0
    new_status: int = 0  # 0=A1 alive, 1=A1 retired, 2=A2 published once.
    owed: int = 3  # Stability obligations for the initial incarnations 1 and 2.


INVENTORY = (1, 2)


def inventory_transitions(state, new_deadline):
    if state.cursor == len(INVENTORY):
        return
    token = INVENTORY[state.cursor]
    slot = state.slots.index(token) if token in state.slots else None
    # resolve/check/delete is ONE assumed atomic primitive. Mapping movement and
    # slot reuse cannot interleave inside it. No lock implementation is modeled.
    values = list(state.slots)
    removed = 0
    if slot is not None:
        deadline = new_deadline if token == 3 else DUE
        if deadline <= CUTOFF:
            values[slot] = 0
            removed = token
    yield {
        "actor": "cleaner", "action": "consume", "token": token,
        "resolved_slot": slot, "removed_incarnation": removed,
    }, replace(
        state,
        slots=tuple(values),
        cursor=state.cursor + 1,
        new_status=1 if removed == 1 else state.new_status,
        owed=state.owed & ~(1 << (removed - 1)) if removed else state.owed,
    )

    moved = tuple(reversed(state.slots))
    if moved != state.slots:
        yield {"actor": "migrator", "action": "relocate"}, replace(state, slots=moved)
    if 1 in state.slots:
        values = tuple(0 if item == 1 else item for item in state.slots)
        yield {"actor": "writer", "action": "delete_old", "incarnation": 1}, replace(
            state, slots=values, new_status=1, owed=state.owed & ~1
        )
    if state.new_status == 1:
        for slot, occupant in enumerate(state.slots):
            if occupant == 0:
                values = list(state.slots)
                values[slot] = 3
                yield {
                    "actor": "writer", "action": "reuse", "slot": slot,
                    "new_incarnation": 3, "new_deadline": new_deadline,
                }, replace(state, slots=tuple(values), new_status=2)


def growth_family():
    samples = []
    for k in range(1, 5):
        before = GrowthState(length=k, cursor=k - 1)
        appended = next(s for a, s in growth_transitions(before, None) if a["action"] == "append")
        scanned = next(s for a, s in growth_transitions(appended, None) if a["action"] == "scan")
        assert appended == GrowthState(length=k + 1, cursor=k - 1)
        assert scanned == GrowthState(length=k + 1, cursor=k)
        samples.append({"k": k, "before": asdict(before), "after_scan": asdict(scanned), "after_append": asdict(appended)})
    return {
        "claim": "with no length cap, a phase chasing current length has no bound in its initial length",
        "basis": "parameter induction in DYNAMIC_DIRECTORY_AUTHOR.md; finite samples are NOT an infinite-state proof",
        "base": {"length": 1, "cursor": 0, "done": False},
        "schema": ["(length=k,cursor=k-1,done=false)", "append -> (k+1,k-1,false)", "scan -> (k+1,k,false)"],
        "all_k_domain": "integers k>=1",
        "samples_checked_by_transition_function": samples,
        "finite_exact_state_lasso_claimed": False,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output", type=Path,
        default=Path(__file__).resolve().parent.parent / "results" / "dynamic-directory.json",
    )
    args = parser.parse_args()
    output = {
        "schema_version": 1, "date": "2026-11-29", "python": sys.version,
        "source_sha256": sha256(Path(__file__).read_bytes()).hexdigest(),
        "scope": "complete finite ideal-atomic graphs plus a separately stated hand parameter induction",
        "not_claimed": ["Rust memory model", "Lean proof", "lock protocol", "wall-clock bound", "novelty", "hardware performance"],
        "cutoff": CUTOFF, "due": DUE, "future": FUTURE,
        "state_limit_per_graph": STATE_LIMIT,
        "terminal_reduction": "stop after target deletion or phase completion; later unrelated activity is omitted",
    }
    expectations = []

    physical = []
    for relocation in (True, False):
        graph = Graph(ScanState(), lambda s: scan_transitions(s, relocation))
        cycle = shortest_cycle(
            graph, lambda s: s.position >= 0,
            ("scan", "phase_end", "relocate") if relocation else ("scan", "phase_end"),
        )
        expected = cycle is not None if relocation else cycle is None
        bound = None if relocation else dag_longest_cleaner_path(graph)
        expectations.append(expected and (relocation or bound == 2))
        case = {
            "name": "bidirectional_repeated_relocation" if relocation else "physical_relocation_frozen",
            "fixed_physical_slots": 2, "stable_due_incarnation": "A",
            "logical_record_changes": False,
            "lasso": cycle, "cleaner_steps_bound": bound, "graph": graph.data(),
        }
        physical.append(case)
        print(case["name"], len(graph.states), len(graph.edges), "lasso", cycle is not None, flush=True)
    output["physical_cursor_cases"] = physical

    growth = []
    for cap in (1, 2, 3):
        graph = Graph(GrowthState(), lambda s: growth_transitions(s, cap))
        longest = dag_longest_cleaner_path(graph)
        expectations.append(longest == cap + 1 and all(s.done or graph.adjacency[i] for i, s in enumerate(graph.states)))
        growth.append({
            "maximum_length": cap, "graph_is_acyclic": longest is not None,
            "maximum_cleaner_steps_including_finish": longest,
            "infinite_growth_claimed_from_this_graph": False, "graph": graph.data(),
        })
        print("bounded_growth", cap, len(graph.states), len(graph.edges), flush=True)
    output["bounded_growth_cases"] = growth
    output["unbounded_growth_parameter_family"] = growth_family()

    reuse = []
    for new_deadline in (FUTURE, DUE):
        for policy in ("slot_without_recheck", "current_deadline", "incarnation_and_deadline"):
            graph = Graph(ReuseState(), lambda s: reuse_transitions(s, policy, new_deadline))
            ttl_failure = graph.first_state_witness(lambda s: s.bad_ttl)
            identity_failure = graph.first_state_witness(lambda s: s.bad_target_identity)
            expected_ttl_failure = policy == "slot_without_recheck" and new_deadline == FUTURE
            expected_identity_failure = policy != "incarnation_and_deadline" and (
                policy == "slot_without_recheck" or new_deadline == DUE
            )
            expectations.append((ttl_failure is not None) == expected_ttl_failure)
            expectations.append((identity_failure is not None) == expected_identity_failure)
            reuse.append({
                "policy": policy, "new_deadline": new_deadline,
                "ttl_safe": ttl_failure is None,
                "specific_incarnation_deletion_safe": identity_failure is None,
                "shortest_ttl_counterexample": ttl_failure,
                "shortest_specific_incarnation_counterexample": identity_failure,
                "graph": graph.data(),
            })
            print("reuse", policy, new_deadline, len(graph.states), len(graph.edges), "TTL-safe", ttl_failure is None, "target-safe", identity_failure is None, flush=True)
    output["reuse_cases"] = reuse

    inventories = []
    for new_deadline in (FUTURE, DUE):
        graph = Graph(InventoryState(), lambda s: inventory_transitions(s, new_deadline))
        stable_failure = graph.first_state_witness(lambda s: s.cursor == len(INVENTORY) and s.owed != 0)
        new_deleted = graph.first_state_witness(lambda s: s.new_status == 2 and 3 not in s.slots)
        wrong_target = graph.first_edge_witness(
            lambda before, action, after: action["action"] == "consume"
            and action["removed_incarnation"] not in (0, action["token"])
        )
        cycle = shortest_cycle(graph, lambda s: s.cursor < len(INVENTORY), ("consume",))
        moved_consumption = graph.first_edge_witness(
            lambda before, action, after: action["action"] == "consume"
            and action["token"] == 1 and action["resolved_slot"] == 1
        )
        reused_consumption = graph.first_edge_witness(
            lambda before, action, after: action["action"] == "consume"
            and action["token"] == 1 and before.new_status == 2
        )
        unique_mapping = all(len([i for i in s.slots if i]) == len(set(s.slots) - {0}) for s in graph.states)
        passed = all(v is None for v in (stable_failure, new_deleted, wrong_target, cycle))
        passed = passed and unique_mapping and moved_consumption is not None and reused_consumption is not None
        expectations.append(passed)
        inventories.append({
            "given_initial_inventory": list(INVENTORY), "new_incarnation": 3,
            "new_deadline": new_deadline, "atomic_resolution_is_assumed": True,
            "stable_initial_due_removed_or_cancelled": stable_failure is None,
            "new_incarnation_never_deleted_by_old_inventory": new_deleted is None,
            "all_deletions_match_token_identity": wrong_target is None,
            "mapping_remains_injective": unique_mapping,
            "cycle_with_cleaner_consumption": cycle,
            "cleaner_consumption_bound": len(INVENTORY),
            "max_observed_consumptions": max(s.cursor for s in graph.states),
            "completion_states": sum(s.cursor == len(INVENTORY) for s in graph.states),
            "completion_states_with_later_due_incarnation": sum(
                s.cursor == len(INVENTORY) and 3 in s.slots and new_deadline <= CUTOFF
                for s in graph.states
            ),
            "migration_then_token_consumption_witness": moved_consumption,
            "delete_reuse_then_old_token_witness": reused_consumption,
            "graph": graph.data(),
        })
        print("fixed_inventory", new_deadline, len(graph.states), len(graph.edges), "pass", passed, flush=True)
    output["fixed_inventory_cases"] = inventories
    output["all_expected_outcomes_observed"] = all(expectations)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(output, sort_keys=True, indent=2) + "\n")
    print("saved", args.output, "all_expected_outcomes_observed", all(expectations), flush=True)
    return 0 if all(expectations) else 1


if __name__ == "__main__":
    raise SystemExit(main())
