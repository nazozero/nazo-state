#!/usr/bin/env python3
"""Narrow two-writer SC construction with prepared, logically disjoint swaps.

Tree: center 0, leaves 1,2,3. A swaps(1,2), owns edges0,1, anchors
edge1 and cleans edge0. B swaps(0,3), owns edge2, which is its anchor.
The charged immutable edge-owner map is [A,A,B]. Per-owner generations may
coincide; there is no global sequence or publication word. Prepared deltas
are supplied before invocation; this is not a writer-admission algorithm.
The second fixed n9 case has two external anchors for a root query.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from collections import deque
from dataclasses import dataclass, replace
from pathlib import Path

from explore_sc import cut_encode, folded, make_tree
from verify_histories import check


INITIAL = (1, 2, 4, 8)
EDGES = ((0, 1), (0, 2), (0, 3))
OWNERS = (0, 0, 1)


def programs(case):
    if case.get("topology") == "two_external":
        labels = (1, 2, 4, 8, 16, 32, 64, 128, 255)
        edges = tuple(make_tree(9))
        owners = (1, 1, 0, 1, -1, 1, -1, 0)
        swaps = ((0, 8), (4, 6))
        routes = ((2, 7), (3, 0, 1, 5))
    else:
        labels, edges, owners = INITIAL, EDGES, OWNERS
        swaps, routes = ((1, 2), (0, 3)), ((0, 1), (2,))
    initial = tuple((base, 0, 0, 0) for base in cut_encode(labels, edges))
    all_images, all_actions, deltas = [], [], []
    for owner, ((a, b), route) in enumerate(zip(swaps, routes)):
        delta = labels[a] ^ labels[b]
        deltas.append(delta)
        anchor = route[-1]
        image, images, actions = list(initial), [initial], []
        for edge in route:
            assert owners[edge] == owner
            image[edge] = (initial[edge][0], delta, 1, anchor)
            images.append(tuple(image))
            actions.append({"kind": "anchor_commit" if edge == anchor else "install", "edge": edge})
        if len(route) > 1:
            edge = route[0]
            base, delta, generation, anchor = image[edge]
            image[edge] = (base ^ delta, 0, generation, anchor)
            images.append(tuple(image))
            actions.append({"kind": "cleanup", "edge": edge})
        all_images.append(images)
        all_actions.append(actions)
    return labels, edges, owners, swaps, deltas, all_images, all_actions


def projection(words, ports, vertex, initial, owners, erase_colors=False):
    projected = (folded(initial) if vertex == 0 else 0) ^ folded(
        base ^ delta for base, delta, _, _ in words)
    groups = {}
    for word, edge in zip(words, ports):
        owner = 0 if erase_colors else owners[edge]
        groups.setdefault(owner, []).append(word)
    terms = []
    for owner, group in sorted(groups.items()):
        maximum = max(word[2] for word in group)
        residual = folded(delta for _, delta, generation, _ in group if generation == maximum)
        settled = any(delta == 0 and generation == maximum
                      for _, delta, generation, _ in group)
        if not residual or settled:
            continue
        anchor = next(anchor for _, _, generation, anchor in group if generation == maximum)
        if anchor in ports:
            observed = words[ports.index(anchor)][2]
            if observed < maximum:
                projected ^= residual
        else:
            terms.append((owner, maximum, residual, anchor))
    return projected, tuple(terms)


@dataclass(frozen=True)
class State:
    a: int = 0
    b: int = 0
    response_a: int | None = None
    response_b: int | None = None
    query: int = 0
    stage: str = "invoke"
    index: int = 0
    words: tuple = ()
    phase_samples: tuple = ()
    call: int = 0
    answers: tuple = ()


def explore(case, cap):
    initial, edges, owners, swaps, deltas, images, actions = programs(case)
    images_a, images_b = images
    actions_a, actions_b = actions
    length_a, length_b = len(actions_a), len(actions_b)
    vertices = case["queries"]
    ports = [[edge for edge, pair in enumerate(edges) if vertex in pair] for vertex in vertices]
    start = State()
    queue = deque([start])
    parents = {start: None}
    histories = {}
    transitions, retries, terminals, max_external, max_completed_external = 0, 0, 0, 0, 0

    def push(previous, successor, event):
        nonlocal transitions
        transitions += 1
        if successor not in parents:
            parents[successor] = previous, event
            queue.append(successor)
            if len(parents) > cap:
                raise RuntimeError(f"{case['name']}: exceeded {cap} states")

    def trace(state):
        events = []
        while parents[state] is not None:
            previous, event = parents[state]
            events.append(event)
            state = previous
        return list(reversed(events))

    while queue:
        state = queue.popleft()
        done_reading = state.query == len(vertices)
        if state.a == length_a and state.b == length_b and done_reading:
            operations = [
                {"id": "A", "kind": "swap", "a": swaps[0][0], "b": swaps[0][1],
                 "call": 0, "return": state.response_a},
                {"id": "B", "kind": "swap", "a": swaps[1][0], "b": swaps[1][1],
                 "call": 1, "return": state.response_b},
            ] + [{"id": f"r{i}", "kind": "read", "vertex": vertex, "result": result,
                  "call": call, "return": response}
                 for i, (vertex, result, call, response) in enumerate(state.answers)]
            history = {"name": case["name"], "initial": list(initial), "operations": operations}
            signature = state.response_a, state.response_b, state.answers
            if signature not in histories:
                verdict = check(history)
                histories[signature] = verdict["linearizable"]
                if not verdict["linearizable"]:
                    return {"case": case, "complete_state_space": False,
                            "found_counterexample": True, "states": len(parents),
                            "transitions": transitions, "history": history,
                            "oracle": verdict, "trace": trace(state)}
            terminals += 1
            continue
        writer_steps = state.a + state.b
        if state.a < length_a:
            successor = replace(state, a=state.a + 1,
                                response_a=10 * (writer_steps + 1) + 1
                                if state.a + 1 == length_a else state.response_a)
            push(state, successor, {"actor": "A", "position": state.a + 1, **actions_a[state.a]})
        if state.b < length_b:
            successor = replace(state, b=state.b + 1,
                                response_b=10 * (writer_steps + 1) + 1
                                if state.b + 1 == length_b else state.response_b)
            push(state, successor, {"actor": "B", "position": state.b + 1, **actions_b[state.b]})
        if done_reading:
            continue
        image = tuple(images_a[state.a][edge] if owner == 0 else
                      images_b[state.b][edge] if owner == 1 else images_a[0][edge]
                      for edge, owner in enumerate(owners))
        q = state.query
        local = ports[q]
        event = {"actor": "reader", "query": q, "stage": state.stage,
                 "writer_positions": [state.a, state.b]}
        if state.stage == "invoke":
            successor = replace(state, stage="collect", index=0, words=(), phase_samples=(),
                                call=10 * writer_steps + 2 * q + 2)
        elif state.stage == "collect":
            word = image[local[state.index]]
            gathered = state.words + (word,)
            event.update(edge=local[state.index], word=list(word))
            if len(gathered) < len(local):
                successor = replace(state, words=gathered, index=state.index + 1)
            else:
                _, terms = projection(gathered, local, vertices[q], initial, owners,
                                      case.get("erase_colors", False))
                max_external = max(max_external, len(terms))
                successor = replace(state, words=gathered, index=0,
                                    stage="anchor" if terms else "validate")
        elif state.stage == "anchor":
            _, terms = projection(state.words, local, vertices[q], initial, owners,
                                  case.get("erase_colors", False))
            owner, generation, residual, anchor = terms[state.index]
            observed = image[anchor][2]
            event.update(owner=owner, edge=anchor, generation=observed)
            samples = state.phase_samples + (observed,)
            successor = replace(state, phase_samples=samples, index=state.index + 1,
                                stage="anchor") if state.index + 1 < len(terms) else \
                replace(state, phase_samples=samples, index=0, stage="validate")
        elif state.stage == "validate":
            observed = image[local[state.index]]
            event.update(edge=local[state.index], word=list(observed))
            if observed != state.words[state.index]:
                retries += 1
                event["retry"] = True
                successor = replace(state, stage="collect", index=0, words=(), phase_samples=())
            elif state.index + 1 < len(local):
                successor = replace(state, index=state.index + 1)
            else:
                successor = replace(state, stage="finish")
        elif state.stage == "finish":
            value, terms = projection(state.words, local, vertices[q], initial, owners,
                                     case.get("erase_colors", False))
            for observed, (_, maximum, residual, _) in zip(state.phase_samples, terms):
                if observed < maximum:
                    value ^= residual
            max_completed_external = max(max_completed_external, len(state.phase_samples))
            answer = vertices[q], value, state.call, 10 * writer_steps + 2 * q + 3
            event["answer"] = value
            successor = replace(state, query=q + 1, stage="invoke", index=0,
                                words=(), phase_samples=(), call=0,
                                answers=state.answers + (answer,))
        else:
            raise AssertionError(state.stage)
        push(state, successor, event)
    return {"case": case, "complete_state_space": True, "found_counterexample": False,
            "states": len(parents), "transitions": transitions, "terminal_states": terminals,
            "distinct_abstract_histories": len(histories), "retry_transitions": retries,
            "max_external_phase_samples_per_attempt": max_external,
            "max_external_phase_samples_completed_read": max_completed_external,
            "initial": initial, "tree_edges": edges, "edge_owner_map": owners,
            "writer_prepared_deltas": deltas, "charged_owner_entries": len(owners),
            "writer_actions": [length_a, length_b]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--case")
    parser.add_argument("--state-cap", type=int, default=250_000)
    args = parser.parse_args()
    cases = [
        {"name": "colored_root_and_leaf", "queries": [0, 1]},
        {"name": "colored_two_anchor_endpoints", "queries": [2, 3]},
        {"name": "colored_n9_two_external_anchors", "queries": [0], "topology": "two_external"},
        {"name": "negative_erased_owner_partition", "queries": [0],
         "erase_colors": True, "expect_counterexample": True},
    ]
    if args.case:
        cases = [case for case in cases if case["name"] == args.case]
    if not cases:
        raise ValueError("unknown case")
    receipt = {
        "schema": 1,
        "scope": "fixed n4star and n9tree, two prepared swaps, disjoint physical and logical ownership, scalar reads",
        "global_publication_words": 0,
        "not_claimed": ["dynamic ownership", "writer operand admission", "overlapping logical domains",
                        "general multiple-external-phase composition theorem", "Rust multiwriter implementation"],
        "state_cap_per_case": args.state_cap, "results": [], "unexpected": [],
        "source_sha256": {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                           for path in (Path(__file__), Path(__file__).with_name("explore_sc.py"),
                                        Path(__file__).with_name("verify_histories.py"))},
    }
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
