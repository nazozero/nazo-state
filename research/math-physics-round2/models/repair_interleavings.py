#!/usr/bin/env python3
"""Exhaustive, bounded microstep model of conservative min-tree repair.

This is an SC transition-system check, not a Rust memory-model checker, a
linearizability proof for the whole store, or a performance benchmark. Every
lock, load, store, branch, publication and unlock is an individual transition.
In particular, an internal repair's two child loads are never made atomic.

Run from any directory:
    python3 repair_interleavings.py --output ../results/model-checks.json

Default output is resolved relative to this script, not the working directory.
Only state counts and shortest counterexample traces are persisted. All
explorations are deterministic and use no third-party package.
"""

from __future__ import annotations

import argparse
from collections import deque
from dataclasses import dataclass
import json
from pathlib import Path
import time

INF = 1_000_000  # Model sentinel for an absent/non-expiring record; no arithmetic.


@dataclass(frozen=True, slots=True)
class Instruction:
    op: str
    node: int = -1
    arg: int = -1
    jump: int = -1


@dataclass(frozen=True, slots=True)
class State:
    records: tuple[int, ...]
    bounds: tuple[int, ...]
    owners: tuple[int, ...]
    pcs: tuple[int, ...]
    regs: tuple[tuple[int, int], ...]


@dataclass(frozen=True, slots=True)
class Case:
    name: str
    leaves: int
    records: tuple[int, ...]
    workers: tuple[tuple[tuple, ...], ...]
    overrides: tuple[tuple[int, int], ...] = ()


def ancestors(node: int) -> list[int]:
    result = []
    while node:
        node = (node - 1) // 2
        result.append(node)
    return result


def descendants(leaves: int, node: int) -> tuple[int, ...]:
    first = leaves - 1
    if node >= first:
        return (node - first,)
    return descendants(leaves, 2 * node + 1) + descendants(leaves, 2 * node + 2)


def compile_worker(leaves: int, operations: tuple[tuple, ...], variant: str) -> tuple[Instruction, ...]:
    code: list[Instruction] = []

    def emit(op: str, node: int = -1, arg: int = -1, jump: int = -1) -> int:
        code.append(Instruction(op, node, arg, jump))
        return len(code) - 1

    def patch_jump(index: int, dest: int) -> None:
        old = code[index]
        code[index] = Instruction(old.op, old.node, old.arg, dest)

    def repair(node: int) -> None:
        if variant != "repair_without_node_lock":
            emit("lock", node)
        emit("load_bound_0", 2 * node + 1)
        emit("load_bound_1", 2 * node + 2)
        emit("store_min_regs", node)
        if variant != "repair_without_node_lock":
            emit("unlock", node)

    for operation in operations:
        kind, *args = operation
        if kind == "write":
            leaf, deadline = args
            node = leaves - 1 + leaf
            emit("lock", node)
            emit("load_bound_0", node)
            no_lower = emit("branch_deadline_ge_reg", node, deadline)
            emit("store_deadline_bound", node, deadline)
            for parent in ancestors(node):
                if variant == "skip_lock_if_no_numeric_decrease":
                    emit("load_bound_0", parent)
                    skip = emit("branch_deadline_ge_reg", parent, deadline)
                emit("lock", parent)
                emit("load_bound_0", parent)
                emit("store_min_deadline", parent, deadline)
                emit("unlock", parent)
                if variant == "skip_lock_if_no_numeric_decrease":
                    patch_jump(skip, len(code))
            patch_jump(no_lower, len(code))
            emit("publish_record", leaf, deadline)
            emit("unlock", node)
        elif kind == "repair_leaf":
            (leaf,) = args
            node = leaves - 1 + leaf
            emit("lock", node)
            emit("load_record_0", leaf)
            if variant == "leaf_repair_publishes_after_unlock":
                emit("unlock", node)
            emit("store_reg_0", node)
            if variant != "leaf_repair_publishes_after_unlock":
                emit("unlock", node)
            # No leaf lock is held during upward repair. This admits more
            # interleavings than an implementation retaining that lock.
            for parent in ancestors(node):
                repair(parent)
        elif kind == "repair_node":
            (node,) = args
            repair(node)
        elif kind == "sample_root":
            cutoff, after_worker = args
            emit("sample_root", 0, cutoff, after_worker)
        else:
            raise ValueError(f"unknown operation: {operation!r}")
    return tuple(code)


def initial_state(case: Case) -> State:
    if case.leaves not in (2, 4):
        raise ValueError("This audit explicitly scopes trees to 2 or 4 leaves")
    bounds = [INF] * (2 * case.leaves - 1)
    bounds[case.leaves - 1 :] = case.records
    for node in range(case.leaves - 2, -1, -1):
        bounds[node] = min(bounds[2 * node + 1], bounds[2 * node + 2])
    for node, value in case.overrides:
        bounds[node] = value
    # Quiescent initial states need tree consistency as well as safe record
    # bounds. A merely conservative root with arbitrary lower leaf summaries
    # could describe an unfinished announcement without its lock owner.
    for node in range(case.leaves - 1):
        assert bounds[node] <= min(bounds[2 * node + 1], bounds[2 * node + 2])
    assert all(bounds[case.leaves - 1 + i] <= d for i, d in enumerate(case.records))
    count = len(case.workers)
    return State(case.records, tuple(bounds), (-1,) * len(bounds), (0,) * count, ((0, 0),) * count)


def invariant_violation(case: Case, state: State) -> dict | None:
    # Stronger than a completed-operation-only query assertion: every node
    # must protect every currently published record in its subtree.
    for node, bound in enumerate(state.bounds):
        for leaf in descendants(case.leaves, node):
            deadline = state.records[leaf]
            if bound > deadline:
                return {
                    "kind": "bound_exceeds_published_deadline",
                    "node": node,
                    "bound": bound,
                    "leaf": leaf,
                    "deadline": deadline,
                }
    return None


def successors(case: Case, programs: tuple[tuple[Instruction, ...], ...], state: State,
               actor: int, variant: str, initial_root: int):
    pc = state.pcs[actor]
    if pc == len(programs[actor]):
        return
    ins = programs[actor][pc]
    op, node, arg, jump = ins.op, ins.node, ins.arg, ins.jump
    if op == "lock" and state.owners[node] != -1:
        return
    if op == "sample_root" and jump >= 0 and state.pcs[jump] != len(programs[jump]):
        return
    observed_options = (state.bounds[0],)
    if op == "sample_root" and variant == "abstract_stale_root_observation":
        observed_options = tuple(sorted({state.bounds[0], initial_root}))
    for sample in observed_options:
        records, bounds, owners = list(state.records), list(state.bounds), list(state.owners)
        pcs, regs = list(state.pcs), list(state.regs)
        r0, r1 = regs[actor]
        pcs[actor] = pc + 1
        event: dict = {"actor": actor, "pc": pc, "op": op}
        observation_violation = None
        if node >= 0:
            event["leaf" if op in ("load_record_0", "publish_record") else "node"] = node
        if op == "lock":
            owners[node] = actor
        elif op == "unlock":
            assert owners[node] == actor
            owners[node] = -1
        elif op == "load_bound_0":
            regs[actor] = (bounds[node], r1)
            event["observed"] = bounds[node]
        elif op == "load_bound_1":
            regs[actor] = (r0, bounds[node])
            event["observed"] = bounds[node]
        elif op == "load_record_0":
            regs[actor] = (records[node], r1)
            event["observed"] = records[node]
        elif op == "branch_deadline_ge_reg":
            event.update(deadline=arg, observed_bound=r0, taken=arg >= r0)
            if arg >= r0:
                pcs[actor] = jump
            event["next_pc"] = pcs[actor]
        elif op in ("store_deadline_bound", "store_min_deadline", "store_min_regs", "store_reg_0"):
            value = arg if op == "store_deadline_bound" else (
                min(r0, arg) if op == "store_min_deadline" else (
                    min(r0, r1) if op == "store_min_regs" else r0))
            event.update(previous=bounds[node], written=value)
            bounds[node] = value
        elif op == "publish_record":
            assert owners[case.leaves - 1 + node] == actor
            event.update(previous=records[node], written=arg)
            records[node] = arg
        elif op == "sample_root":
            event.update(observed=sample, actual_root=bounds[0], cutoff=arg,
                         skipped=sample > arg, after_worker=jump)
            if sample > arg:
                expired = [i for i, d in enumerate(records) if d <= arg]
                if expired:
                    observation_violation = {
                        "kind": "root_skip_misses_currently_published_expiry",
                        "observed_root": sample,
                        "actual_root": bounds[0],
                        "cutoff": arg,
                        "expired_leaves": expired,
                    }
        else:
            raise AssertionError(op)
        yield (State(tuple(records), tuple(bounds), tuple(owners), tuple(pcs), tuple(regs)),
               event, observation_violation)


def explore(case: Case, variant: str, max_states: int, *, check_state_invariant: bool = True) -> dict:
    programs = tuple(compile_worker(case.leaves, worker, variant) for worker in case.workers)
    initial = initial_state(case)
    assert invariant_violation(case, initial) is None
    states = [initial]
    seen = {initial: 0}
    parents: list[tuple[int, dict | None]] = [(-1, None)]
    depths = [0]
    todo = deque([0])
    transitions = terminals = deadlocks = 0
    max_depth = 0
    start = time.monotonic()

    def base_result(status: str) -> dict:
        return {
            "case": case.name,
            "variant": variant,
            "property_checked": "all_node_bounds_and_root_samples" if check_state_invariant else "root_samples_only",
            "leaves": case.leaves,
            "operations": case.workers,
            "initial_records": initial.records,
            "initial_bounds": initial.bounds,
            "instruction_counts": [len(p) for p in programs],
            "status": status,
            "states_reached": len(states),
            "transitions_examined": transitions,
            "terminal_states": terminals,
            "deadlock_states": deadlocks,
            "maximum_explored_depth": max_depth,
            "elapsed_seconds_diagnostic_only": round(time.monotonic() - start, 6),
        }

    while todo:
        index = todo.popleft()
        state = states[index]
        depth = depths[index]
        max_depth = max(max_depth, depth)
        finished = all(pc == len(p) for pc, p in zip(state.pcs, programs))
        if finished:
            terminals += 1
            continue
        enabled = False
        for actor in range(len(programs)):
            for new, event, observation in successors(case, programs, state, actor, variant, initial.bounds[0]):
                enabled = True
                transitions += 1
                violation = observation or (invariant_violation(case, new) if check_state_invariant else None)
                if violation:
                    trace = [event]
                    cursor = index
                    while parents[cursor][0] != -1:
                        previous, previous_event = parents[cursor]
                        assert previous_event is not None
                        trace.append(previous_event)
                        cursor = previous
                    trace.reverse()
                    result = base_result("counterexample")
                    result.update(violation=violation, shortest_trace_length=len(trace),
                                  trace=trace, final_records=new.records, final_bounds=new.bounds)
                    return result
                if new not in seen:
                    if len(states) >= max_states:
                        result = base_result("state_limit_reached_incomplete")
                        result["state_limit"] = max_states
                        return result
                    seen[new] = len(states)
                    states.append(new)
                    parents.append((index, event))
                    depths.append(depth + 1)
                    todo.append(len(states) - 1)
        if not enabled:
            deadlocks += 1
    return base_result("exhausted_no_violation" if not deadlocks else "exhausted_with_deadlock")


def cases() -> list[Case]:
    return [
        Case("two_leaf_shorten_vs_root_repair", 2, (100, 80),
             ((("write", 0, 10),), (("repair_node", 0),))),
        Case("two_leaf_stale_parent_shorten_vs_repair", 2, (100, 100),
             ((("write", 0, 10),), (("repair_node", 0),)), ((0, 5),)),
        Case("two_leaf_two_writers_and_root_repair", 2, (100, 100),
             ((("write", 0, 10),), (("write", 1, 20),), (("repair_node", 0),))),
        Case("two_leaf_renew_then_shorten_with_repairs", 2, (50, 100),
             ((("write", 0, 150), ("write", 0, 10)),
              (("repair_leaf", 0),), (("repair_node", 0),))),
        Case("two_leaf_delete_reinsert_with_repairs", 2, (5, 100),
             ((("write", 0, INF), ("write", 0, 10)),
              (("repair_leaf", 0),), (("repair_node", 0),))),
        Case("four_leaf_mixed_time_child_samples", 4, (100, 110, 120, 130),
             ((("write", 0, 10),), (("write", 2, 20),), (("repair_node", 0),))),
        Case("four_leaf_writer_and_two_repair_levels", 4, (100, 100, 100, 100),
             ((("write", 0, 10),), (("repair_node", 1),), (("repair_node", 0),)),
             ((0, 5), (1, 5))),
        Case("four_leaf_two_writers_cascaded_leaf_repair", 4, (100, 110, 120, 130),
             ((("write", 0, 10),), (("write", 3, 20),), (("repair_leaf", 1),))),
        Case("four_leaf_repeated_deadline_updates", 4, (50, 100, 120, 130),
             ((("write", 0, 200), ("write", 0, 70), ("write", 0, 5)),
              (("repair_leaf", 0),), (("repair_node", 0),))),
        Case("two_leaf_stale_summary_reachable_from_exact_start", 2, (5, 100),
             ((("write", 0, 100), ("write", 0, 10)), (("repair_leaf", 0),))),
        Case("two_leaf_root_sample_after_writer_response", 2, (100, 100),
             ((("write", 0, 10),), (("sample_root", 20, 0),))),
    ]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path,
                        default=Path(__file__).resolve().parents[1] / "results" / "model-checks.json")
    parser.add_argument("--max-states", type=int, default=1_000_000)
    args = parser.parse_args()
    all_cases = cases()
    results = []
    for case in all_cases:
        result = explore(case, "locked_sc", args.max_states)
        results.append(result)
        print(f"{result['status']}: {case.name}: {result['states_reached']} states", flush=True)
    negative_cases = [
        (all_cases[1], "skip_lock_if_no_numeric_decrease"),
        (all_cases[-2], "skip_lock_if_no_numeric_decrease"),
        (all_cases[0], "repair_without_node_lock"),
        (Case("two_leaf_write_vs_unlocked_leaf_repair", 2, (100, 100),
              ((("write", 0, 10),), (("repair_leaf", 0),))), "leaf_repair_publishes_after_unlock"),
        (all_cases[-1], "abstract_stale_root_observation"),
    ]
    for case, variant in negative_cases:
        result = explore(case, variant, args.max_states)
        results.append(result)
        print(f"{result['status']}: {variant}: {result['states_reached']} states", flush=True)
    completed_write_case = Case("root_miss_after_writer_has_released_leaf", 2, (100, 100),
                                ((("write", 0, 10),), (("repair_node", 0),),
                                 (("sample_root", 20, 0),)), ((0, 5),))
    result = explore(completed_write_case, "skip_lock_if_no_numeric_decrease", args.max_states,
                     check_state_invariant=False)
    results.append(result)
    print(f"{result['status']}: completed-write root query: {result['states_reached']} states", flush=True)
    artifact = {
        "schema": 1,
        "audit_date": "2026-11-29",
        "model": "sequentially_consistent_atomic_steps_with_explicit_mutexes",
        "algorithm_status": "control_protocol_and_known_prior_art_not_originality_claim",
        "invariant": "every node bound <= every currently published record deadline in its subtree",
        "initial_condition": "all locks free; every parent <= both child bounds; leaf bound <= record",
        "sentinel": {"infinity": INF, "meaning": "absent_or_no_deadline; never arithmetically changed"},
        "enumeration": "breadth_first_all_enabled_actor_steps; exact_state_deduplication; no random sampling",
        "limitations": [
            "Finite 2- and 4-leaf trees with the listed bounded operation programs; not an unbounded proof.",
            "No allocation, key lookup, generation reuse, transaction commit, WAL, persistence, or reclamation safety model.",
            "Mutex blocking and atomic load/store are model primitives; no Rust compiler or hardware execution.",
            "The stale-root negative case permits an old initial atomic value; it is an abstract observation model, not a complete Rust weak-memory model.",
            "The after-worker query guard is a scheduler relation and adds no memory-order edge in that abstract negative case.",
            "If clients use join/channel/mutex synchronization to order calls, that adds happens-before and must be included in a weak-memory proof.",
            "Elapsed times are model-checker diagnostics, not storage performance results.",
        ],
        "results": results,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(artifact, indent=2) + "\n")
    expected = [r["status"] == "exhausted_no_violation" for r in results[:len(all_cases)]]
    expected += [r["status"] == "counterexample" for r in results[len(all_cases):]]
    return 0 if all(expected) else 1


if __name__ == "__main__":
    raise SystemExit(main())
