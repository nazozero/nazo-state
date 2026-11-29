#!/usr/bin/env python3
"""Independent finite SC check of data-edge anchoring, without a global gate.

The oracle is still the direct logical label array. This model reads no Rust
source; graph helpers and the immutable reader-state container are shared only
with the independently written SC checker.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from collections import deque
from dataclasses import replace
from pathlib import Path

from explore_sc import Reader, cut_encode, folded, make_tree, path_vertices
from verify_histories import check


def program(case):
    initial = case["initial"]
    edges = make_tree(len(initial))
    # Tuple coordinates model fields of one atomically packed machine word.
    words = [(base, 0, 0, 0) for base in cut_encode(initial, edges)]
    images = [tuple(words)]
    actions, operations = [], []
    labels = list(initial)

    def action(kind, **data):
        actions.append({"kind": kind, **data})
        images.append(tuple(words))

    for generation, (a, b) in enumerate(case["swaps"], 1):
        action("invoke", generation=generation, a=a, b=b)
        call = 10 * len(actions)
        delta = labels[a] ^ labels[b]
        assert delta
        path = path_vertices(edges, a, b)
        ordered = [next(i for i, edge in enumerate(edges) if set(edge) == {u, v})
                   for u, v in zip(path, path[1:])]
        anchor = ordered[-1]
        if case["ordering"] == "ordered":
            route = list(ordered)
        else:
            route, u, v = [], a, b
            while u != v:
                child = max(u, v)
                i, (parent, _) = next((i, edge) for i, edge in enumerate(edges)
                                     if edge[1] == child)
                route.append(i)
                if child == u:
                    u = parent
                else:
                    v = parent
            route = [edge for edge in route if edge != anchor] + [anchor]
        if case.get("mutation") == "anchor_first":
            route = [anchor] + [edge for edge in route if edge != anchor]
        for edge in route:
            base, previous_delta, previous_generation, _ = words[edge]
            assert previous_generation < generation
            words[edge] = (base ^ previous_delta, delta, generation, anchor)
            action("anchor_commit" if edge == anchor else "install", edge=edge,
                   word=list(words[edge]))
        if len(route) > 1:
            cleanup = ordered[0]
            assert cleanup != anchor
            base, previous_delta, _, _ = words[cleanup]
            words[cleanup] = (base ^ previous_delta, 0, generation, anchor)
            action("cleanup", edge=cleanup, word=list(words[cleanup]))
        labels[a], labels[b] = labels[b], labels[a]
        action("response", generation=generation)
        operations.append({"id": f"w{generation}", "kind": "swap", "a": a,
                           "b": b, "call": call, "return": 10 * len(actions)})
    return edges, images, actions, operations


def summarize(words, ports, offset):
    projected = offset ^ folded(base ^ delta for base, delta, _, _ in words)
    maximum = max(generation for _, _, generation, _ in words)
    residual = folded(delta for _, delta, generation, _ in words if generation == maximum)
    settled = any(generation == maximum and delta == 0
                  for _, delta, generation, _ in words)
    if residual == 0 or settled:
        return projected, maximum, residual, None, None
    anchor = next(anchor for _, _, generation, anchor in words if generation == maximum)
    if anchor in ports:
        sample = words[ports.index(anchor)][2]
        return projected, maximum, residual, None, sample
    return projected, maximum, residual, anchor, None


def explore(case, cap):
    edges, images, actions, writes = program(case)
    vertices = case["queries"]
    ports = [[i for i, edge in enumerate(edges) if v in edge] for v in vertices]
    offsets = [folded(case["initial"]) if v == 0 else 0 for v in vertices]
    start = Reader()
    pending = deque([start])
    predecessor = {start: None}
    histories = {}
    transitions, retries, terminals = 0, 0, 0

    def push(previous, next_state, event):
        nonlocal transitions
        transitions += 1
        if next_state not in predecessor:
            predecessor[next_state] = previous, event
            pending.append(next_state)
            if len(predecessor) > cap:
                raise RuntimeError(f"{case['name']}: exceeded {cap} states")

    def trace(state):
        path = []
        while predecessor[state] is not None:
            previous, event = predecessor[state]
            path.append(event)
            state = previous
        return list(reversed(path))

    while pending:
        state = pending.popleft()
        if state.query == len(vertices):
            history = {"name": case["name"], "initial": case["initial"],
                       "operations": list(writes) + [
                           {"id": f"r{i}", "kind": "read", "vertex": vertex,
                            "result": value, "call": call, "return": response}
                           for i, (vertex, value, call, response) in enumerate(state.answers)]}
            if state.answers not in histories:
                verdict = check(history)
                histories[state.answers] = verdict["linearizable"]
                if not verdict["linearizable"]:
                    return {"case": case, "complete_state_space": False,
                            "found_counterexample": True, "states": len(predecessor),
                            "transitions": transitions, "history": history,
                            "oracle": verdict, "trace": trace(state)}
            terminals += 1
            continue
        if state.writer < len(actions):
            push(state, replace(state, writer=state.writer + 1),
                 {"actor": "writer", "position": state.writer + 1,
                  **actions[state.writer]})
        image = images[state.writer]
        q = state.query
        local = ports[q]
        event = {"actor": "reader", "query": q, "stage": state.stage,
                 "writer_position": state.writer}
        if state.stage == "invoke":
            successor = replace(state, stage="collect", index=0, words=(), frontier=None,
                                call=10 * state.writer + 2 * q + 1)
        elif state.stage == "collect":
            word = image[local[state.index]]
            gathered = state.words + (word,)
            event.update(edge=local[state.index], word=list(word))
            if len(gathered) < len(local):
                successor = replace(state, words=gathered, index=state.index + 1)
            else:
                _, _, _, anchor, _ = summarize(gathered, local, offsets[q])
                stage = "anchor" if anchor is not None else \
                    "validate" if case.get("validation", True) else "finish"
                successor = replace(state, words=gathered, stage=stage, index=0)
        elif state.stage == "anchor":
            _, _, _, anchor, _ = summarize(state.words, local, offsets[q])
            assert anchor is not None
            observed = image[anchor][2]
            event.update(edge=anchor, generation=observed)
            successor = replace(state, frontier=observed,
                                stage="validate" if case.get("validation", True) else "finish")
        elif state.stage == "validate":
            word = image[local[state.index]]
            event.update(edge=local[state.index], word=list(word))
            if word != state.words[state.index]:
                retries += 1
                event["retry"] = True
                successor = replace(state, stage="collect", index=0, words=(), frontier=None)
            elif state.index + 1 < len(local):
                successor = replace(state, index=state.index + 1)
            else:
                successor = replace(state, stage="finish")
        elif state.stage == "finish":
            projected, maximum, residual, anchor, embedded = summarize(state.words, local, offsets[q])
            observed = state.frontier if anchor is not None else embedded
            value = projected ^ (residual if observed is not None and observed < maximum else 0)
            response = 10 * state.writer + 2 * q + 2
            event["answer"] = value
            answer = vertices[q], value, state.call, response
            successor = Reader(writer=state.writer, query=q + 1, answers=state.answers + (answer,))
        else:
            raise AssertionError(state.stage)
        push(state, successor, event)
    return {"case": case, "complete_state_space": True,
            "found_counterexample": False, "states": len(predecessor),
            "transitions": transitions, "terminal_states": terminals,
            "distinct_abstract_histories": len(histories), "retry_transitions": retries}


def suite():
    cases = []
    for ordering in ("ordered", "two_ended"):
        cases.append({"name": f"anchor_n3_{ordering}_two_labels", "initial": [1, 2, 3],
                      "swaps": [(1, 2), (0, 1)], "queries": [0, 2], "ordering": ordering})
        cases.append({"name": f"anchor_n5_{ordering}_remote_status", "initial": [1, 2, 4, 8, 15],
                      "swaps": [(2, 4), (1, 3)], "queries": [0, 2], "ordering": ordering})
        cases.append({"name": f"anchor_n5_{ordering}_overwritten_anchor", "initial": [1, 2, 4, 8, 15],
                      "swaps": [(2, 4), (4, 3)], "queries": [0, 4], "ordering": ordering})
    base = {"initial": [1, 2, 3], "swaps": [(1, 2), (0, 1)],
            "queries": [0], "ordering": "ordered"}
    cases.append({**base, "name": "anchor_negative_anchor_first", "mutation": "anchor_first",
                  "expect_counterexample": True})
    cases.append({**base, "name": "anchor_negative_no_validation", "validation": False,
                  "expect_counterexample": True})
    return cases


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--case")
    parser.add_argument("--state-cap", type=int, default=250_000)
    args = parser.parse_args()
    cases = [case for case in suite() if args.case is None or case["name"] == args.case]
    if not cases:
        raise ValueError("unknown case")
    receipt = {"schema": 1, "scope": "finite SC anchored publication, scalar label history oracle",
               "state_cap_per_case": args.state_cap, "results": [], "unexpected": [],
               "source_sha256": {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                                  for path in (Path(__file__), Path(__file__).with_name("explore_sc.py"),
                                               Path(__file__).with_name("verify_histories.py"))}}
    for case in cases:
        try:
            result = explore(case, args.state_cap)
        except RuntimeError as error:
            result = {"case": case, "complete_state_space": False,
                      "found_counterexample": None, "budget_error": str(error)}
        if result["found_counterexample"] != case.get("expect_counterexample", False):
            receipt["unexpected"].append(case["name"])
        receipt["results"].append(result)
    output = json.dumps(receipt, indent=2) + "\n"
    if args.out:
        args.out.write_text(output)
    else:
        print(output, end="")
    if receipt["unexpected"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
