#!/usr/bin/env python3
"""Independent bounded SC exploration of the Issue #25 edge-word protocol.

This imports only the abstract direct-array history oracle. It independently
constructs tree edge values by cuts and writer paths by BFS; no Rust or parent
checker code is loaded. Memoization merges equal physical/reader/history states.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from collections import deque
from dataclasses import dataclass, replace
from functools import reduce
from operator import xor
from pathlib import Path

from verify_histories import check


def folded(values):
    return reduce(xor, values, 0)


def make_tree(n):
    return [(0 if v <= 3 else (v - 2) // 2, v) for v in range(1, n)]


def path_vertices(edges, start, target):
    todo = deque([(start, [start])])
    seen = {start}
    while todo:
        vertex, path = todo.popleft()
        if vertex == target:
            return path
        for a, b in edges:
            neighbor = b if a == vertex else a if b == vertex else None
            if neighbor is not None and neighbor not in seen:
                seen.add(neighbor)
                todo.append((neighbor, path + [neighbor]))
    raise AssertionError("disconnected tree")


def cut_encode(labels, edges):
    result = []
    for removed, (_, child) in enumerate(edges):
        seen, todo = {child}, [child]
        while todo:
            vertex = todo.pop()
            for i, (a, b) in enumerate(edges):
                if i == removed:
                    continue
                neighbor = b if a == vertex else a if b == vertex else None
                if neighbor is not None and neighbor not in seen:
                    seen.add(neighbor)
                    todo.append(neighbor)
        assert 0 not in seen
        result.append(folded(labels[v] for v in seen))
    return result


def writer_program(initial, swaps, ordering, cleanup, mutation):
    edges = make_tree(len(initial))
    words = [(value, 0, 0) for value in cut_encode(initial, edges)]
    frontier = 0
    # Every state is (all edge tuples, committed frontier), after that many
    # atomic actions. Invoke/response actions change only the history clock.
    images = [(tuple(words), frontier)]
    actions = []
    operations = []
    labels = list(initial)

    def action(kind, **data):
        actions.append({"kind": kind, **data})
        images.append((tuple(words), frontier))

    for generation, (a, b) in enumerate(swaps, 1):
        delta = labels[a] ^ labels[b]
        assert delta, "suite uses nontrivial distinct-label swaps"
        action("invoke", generation=generation, a=a, b=b)
        call = 10 * len(actions)
        if ordering == "ordered":
            vertices = path_vertices(edges, a, b)
            route = [next(i for i, edge in enumerate(edges)
                          if set(edge) == {u, v})
                     for u, v in zip(vertices, vertices[1:])]
        else:
            route = []
            u, v = a, b
            while u != v:
                child = max(u, v)
                i, (parent, _) = next((i, edge) for i, edge in enumerate(edges)
                                     if edge[1] == child)
                route.append(i)
                if child == u:
                    u = parent
                else:
                    v = parent
        for position, edge in enumerate(route):
            base, old_delta, old_generation = words[edge]
            assert old_generation <= frontier
            words[edge] = (base ^ old_delta, delta, generation)
            action("install", edge=edge, word=list(words[edge]))
            if mutation == "early_commit" and position == 0:
                frontier = generation
                action("commit", generation=generation)
        if mutation != "early_commit":
            frontier = generation
            action("commit", generation=generation)
        if cleanup in ("eager", "boundary"):
            to_clean = route if cleanup == "eager" else [
                edge for edge in route if a in edges[edge] or b in edges[edge]]
            for edge in to_clean:
                base, old_delta, _ = words[edge]
                retained = 0 if mutation == "reset_stable_generation" else generation
                words[edge] = (base ^ old_delta, 0, retained)
                action("cleanup", edge=edge, word=list(words[edge]))
        labels[a], labels[b] = labels[b], labels[a]
        action("response", generation=generation)
        operations.append({"id": f"w{generation}", "kind": "swap", "a": a,
                           "b": b, "call": call, "return": 10 * len(actions)})
    return edges, images, actions, operations


def decode(words, offset, frontier, decoder):
    base = offset ^ folded(word[0] for word in words)
    if decoder in ("maximum", "settled"):
        maximum = max(word[2] for word in words)
        if decoder == "settled" and any(delta == 0 and generation == maximum
                                        for _, delta, generation in words):
            return base ^ folded(word[1] for word in words)
        base ^= folded(delta for _, delta, generation in words if generation < maximum)
        residue = folded(delta for _, delta, generation in words if generation == maximum)
        return base ^ (residue if frontier is not None and maximum <= frontier else 0)
    return base ^ folded(delta for _, delta, generation in words
                         if frontier is not None and generation <= frontier)


def needs_frontier(words, decoder):
    if decoder in ("maximum", "settled"):
        maximum = max(word[2] for word in words)
        if decoder == "settled" and any(delta == 0 and generation == maximum
                                        for _, delta, generation in words):
            return False
        return folded(delta for _, delta, generation in words if generation == maximum) != 0
    coefficients = {}
    for _, delta, generation in words:
        coefficients[generation] = coefficients.get(generation, 0) ^ delta
    return any(coefficients.values())


@dataclass(frozen=True)
class Reader:
    writer: int = 0
    query: int = 0
    stage: str = "invoke"
    index: int = 0
    words: tuple = ()
    frontier: int | None = None
    call: int = 0
    # Each answer is (vertex, value, invocation index, response index).
    answers: tuple = ()


def explore(case, cap=250_000):
    edges, images, actions, writes = writer_program(
        case["initial"], case["swaps"], case["ordering"], case["cleanup"],
        case.get("mutation", "none"))
    vertices = case["queries"]
    incident = [[i for i, edge in enumerate(edges) if v in edge] for v in vertices]
    mode = case.get("frontier_placement", "inside")
    decoder = case.get("decoder", "maximum")
    validate = case.get("validation", True)
    offsets = [folded(case["initial"]) if v == 0 else 0 for v in vertices]
    first = Reader()
    pending = deque([first])
    predecessor = {first: None}
    transitions = 0
    successful = 0
    histories = {}
    retries = 0

    def trace(state):
        result = []
        while predecessor[state] is not None:
            previous, event = predecessor[state]
            result.append(event)
            state = previous
        return list(reversed(result))

    def push(previous, successor, event):
        nonlocal transitions
        transitions += 1
        if successor not in predecessor:
            predecessor[successor] = (previous, event)
            pending.append(successor)
            if len(predecessor) > cap:
                raise RuntimeError(f"{case['name']}: exceeded explicit {cap}-state cap")

    while pending:
        state = pending.popleft()
        if state.query == len(vertices):
            operations = list(writes) + [
                {"id": f"r{i}", "kind": "read", "vertex": v, "result": value,
                 "call": call, "return": response}
                for i, (v, value, call, response) in enumerate(state.answers)]
            history = {"name": case["name"], "initial": case["initial"],
                       "operations": operations}
            signature = state.answers
            if signature not in histories:
                verdict = check(history)
                histories[signature] = verdict["linearizable"]
                if not verdict["linearizable"]:
                    return {"case": case, "complete_state_space": False,
                            "found_counterexample": True, "states": len(predecessor),
                            "transitions": transitions, "history": history,
                            "oracle": verdict, "trace": trace(state)}
            successful += 1
            continue

        if state.writer < len(actions):
            push(state, replace(state, writer=state.writer + 1),
                 {"actor": "writer", "position": state.writer + 1,
                  **actions[state.writer]})

        current_words, current_frontier = images[state.writer]
        q = state.query
        ports = incident[q]
        event = {"actor": "reader", "query": q, "stage": state.stage,
                 "writer_position": state.writer}
        if state.stage == "invoke":
            successor = replace(state, stage="early" if mode == "early" else "first",
                                index=0, words=(), frontier=None,
                                call=10 * state.writer + 2 * q + 1)
        elif state.stage == "early":
            successor = replace(state, frontier=current_frontier, stage="first")
            event["frontier"] = current_frontier
        elif state.stage == "first":
            word = current_words[ports[state.index]]
            gathered = state.words + (word,)
            event.update(edge=ports[state.index], word=list(word))
            if len(gathered) < len(ports):
                successor = replace(state, words=gathered, index=state.index + 1)
            else:
                next_stage = "middle" if mode == "inside" and needs_frontier(gathered, decoder) \
                    else "validate" if validate else "late" if mode == "late" \
                    and needs_frontier(gathered, decoder) else "finish"
                successor = replace(state, words=gathered, index=0, stage=next_stage)
        elif state.stage == "middle":
            successor = replace(state, frontier=current_frontier,
                                stage="validate" if validate else "finish")
            event["frontier"] = current_frontier
        elif state.stage == "validate":
            observed = current_words[ports[state.index]]
            event.update(edge=ports[state.index], word=list(observed))
            if observed != state.words[state.index]:
                retries += 1
                event["retry"] = True
                successor = replace(state, stage="early" if mode == "early" else "first",
                                    index=0, words=(), frontier=None)
            elif state.index + 1 < len(ports):
                successor = replace(state, index=state.index + 1)
            else:
                successor = replace(state, stage="late" if mode == "late"
                                    and needs_frontier(state.words, decoder) else "finish")
        elif state.stage == "late":
            successor = replace(state, frontier=current_frontier, stage="finish")
            event["frontier"] = current_frontier
        elif state.stage == "finish":
            value = decode(state.words, offsets[q], state.frontier, decoder)
            response = 10 * state.writer + 2 * q + 2
            answer = (vertices[q], value, state.call, response)
            event["answer"] = value
            successor = Reader(writer=state.writer, query=q + 1,
                               answers=state.answers + (answer,))
        else:
            raise AssertionError(state.stage)
        push(state, successor, event)

    return {"case": case, "complete_state_space": True,
            "found_counterexample": False, "states": len(predecessor),
            "transitions": transitions, "terminal_states": successful,
            "distinct_abstract_histories": len(histories),
            "retry_transitions": retries}


def suite():
    cases = []
    for cleanup in ("eager", "lazy"):
        for decoder in ("all_groups", "maximum"):
            cases.append({"name": f"n3_{cleanup}_{decoder}_two_labels",
                          "initial": [1, 2, 3], "swaps": [(1, 2), (0, 1)],
                          "queries": [0, 2], "ordering": "ordered",
                          "cleanup": cleanup, "decoder": decoder})
    for ordering in ("ordered", "two_ended"):
        for cleanup in ("eager", "lazy"):
            cases.append({"name": f"n5_{ordering}_{cleanup}",
                          "initial": [1, 2, 4, 8, 15], "swaps": [(2, 4), (1, 3)],
                          "queries": [0], "ordering": ordering, "cleanup": cleanup})
        cases.append({"name": f"n5_{ordering}_boundary_settled",
                      "initial": [1, 2, 4, 8, 15], "swaps": [(2, 4), (1, 3)],
                      "queries": [0, 1], "ordering": ordering,
                      "cleanup": "boundary", "decoder": "settled"})
    # Probing a precise surviving variation, not assuming it is a counterexample.
    cases.append({"name": "n3_lazy_maximum_early_frontier_challenger",
                  "initial": [1, 2, 3], "swaps": [(1, 2), (0, 1)],
                  "queries": [0, 2], "ordering": "ordered", "cleanup": "lazy",
                  "frontier_placement": "early"})
    base = {"initial": [1, 2, 3], "swaps": [(1, 2), (0, 1)],
            "queries": [0], "ordering": "ordered", "cleanup": "eager"}
    for name, change in [
            ("no_validation", {"validation": False}),
            ("early_commit", {"mutation": "early_commit"}),
            ("early_frontier_eager", {"frontier_placement": "early"}),
            ("late_frontier", {"frontier_placement": "late"}),
            ("early_frontier_lazy_all_groups", {"cleanup": "lazy",
                "frontier_placement": "early", "decoder": "all_groups"}),
            ("reset_stable_generation", {"mutation": "reset_stable_generation",
                "swaps": [(1, 2)] * 3}),
    ]:
        cases.append({**base, **change, "name": "negative_" + name,
                      "expect_counterexample": True})
    return cases


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--case", help="run one named case")
    parser.add_argument("--state-cap", type=int, default=250_000)
    args = parser.parse_args()
    cases = [case for case in suite() if args.case is None or case["name"] == args.case]
    if not cases:
        raise ValueError("unknown case")
    results = []
    unexpected = []
    for case in cases:
        try:
            result = explore(case, args.state_cap)
        except RuntimeError as error:
            result = {"case": case, "complete_state_space": False,
                      "found_counterexample": None, "budget_error": str(error)}
        if result["found_counterexample"] != case.get("expect_counterexample", False):
            unexpected.append(case["name"])
        results.append(result)
    receipt = {"schema": 1, "scope": "finite SC interleavings, scalar label specification",
               "state_cap_per_case": args.state_cap,
               "source_sha256": {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                                  for path in (Path(__file__), Path(__file__).with_name("verify_histories.py"))},
               "unexpected": unexpected, "results": results}
    output = json.dumps(receipt, indent=2) + "\n"
    if args.out:
        args.out.write_text(output)
    else:
        print(output, end="")
    if unexpected:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
