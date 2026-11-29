#!/usr/bin/env python3
"""Independent finite controls for the replacement-only local seal decoder."""

import argparse
import hashlib
import json
from collections import deque
from dataclasses import replace
from pathlib import Path

from explore_sc import Reader, cut_encode, folded, make_tree
from verify_histories import check


def local(words):
    maximum = max(generation for _, _, generation, _ in words)
    result = folded(base for base, _, _, _ in words)
    result ^= folded(delta for _, delta, generation, _ in words if generation < maximum)
    if any(seal for _, _, generation, seal in words if generation == maximum):
        result ^= folded(delta for _, delta, generation, _ in words if generation == maximum)
    return result


def ports(edges, vertex):
    return [edge for edge, pair in enumerate(edges) if vertex in pair]


def read(image, edges, vertex):
    return local(tuple(image[edge] for edge in ports(edges, vertex)))


def route(edges, target):
    path = []
    vertex = edges[target - 1][0]
    while vertex:
        path.append(vertex - 1)
        vertex = edges[vertex - 1][0]
    return path + [target - 1]


def coherent_sweep():
    results = []
    for n in range(3, 10):
        edges = make_tree(n)
        labels = [0] + [(v + 1) % 4 for v in range(1, n)]
        labels[0] = folded(labels[1:])
        initial = tuple((base, 0, 0, 0) for base in cut_encode(labels, edges))
        counters = {"vertices": n, "request_depth": 2, "requests": 0,
                    "noops": 0, "modifying_replacements": 0,
                    "installation_stores": 0, "checked_images": 0,
                    "visible_label_checks": 0, "max_path_length": 0}

        def inspect(image, expected):
            assert folded(expected) == 0
            for vertex in range(1, n):
                actual = read(image, edges, vertex)
                assert actual == expected[vertex], {"n": n, "vertex": vertex,
                                                     "expected": expected, "actual": actual,
                                                     "image": image}
            counters["checked_images"] += 1
            counters["visible_label_checks"] += n - 1

        def descend(values, words, generation, depth):
            if depth == 0:
                return
            for vertex in range(1, n):
                for target in range(4):
                    counters["requests"] += 1
                    delta = values[vertex] ^ target
                    if delta == 0:
                        counters["noops"] += 1
                        inspect(words, values)
                        descend(values, words, generation, depth - 1)
                        continue
                    successor = list(values)
                    successor[vertex] = target
                    successor[0] ^= delta
                    next_generation = generation + 1
                    path = route(edges, vertex)
                    counters["max_path_length"] = max(counters["max_path_length"], len(path))
                    image = list(words)
                    for edge in path:
                        base, old_delta, old_generation, _ = image[edge]
                        assert old_generation < next_generation
                        sealed = int(edge == vertex - 1)
                        image[edge] = base ^ old_delta, delta, next_generation, sealed
                        counters["installation_stores"] += 1
                        inspect(image, successor if sealed else values)
                    counters["modifying_replacements"] += 1
                    descend(tuple(successor), tuple(image), next_generation, depth - 1)

        inspect(initial, labels)
        descend(tuple(labels), initial, 0, 2)
        choices = (n - 1) * 4
        assert counters["requests"] == choices + choices ** 2
        assert counters["noops"] + counters["modifying_replacements"] == counters["requests"]
        results.append(counters)
    assert sum(result["requests"] for result in results) == 3388
    return results


def controls():
    edges = make_tree(5)
    pending = [(0, 0, 0, 0)] * 4
    pending[0] = (0, 1, 1, 0)
    committed = list(pending)
    committed[0] = (0, 1, 1, 1)
    footprint = ports(edges, 1)
    erased_a = [pending[edge][:3] for edge in footprint]
    erased_b = [committed[edge][:3] for edge in footprint]
    assert erased_a == erased_b
    assert read(pending, edges, 1) == 0 and read(committed, edges, 1) == 1

    hidden_image = list(pending)
    hidden_image[3] = (0, 1, 1, 1)
    hidden_wrong = read(hidden_image, edges, 0)
    assert hidden_wrong == 0  # Actual balancing root is 1 after replacing v4.

    swapped = [(1, 3, 1, 0), (2, 3, 1, 1)]
    swap_wrong = read(swapped, make_tree(3), 1)
    assert swap_wrong == 1  # Correct leaf 1 is 2 after the completed swap.

    wrapped = [(0, 0, 0, 0)] * 5
    wrapped[0] = (1, 2, 0, 0)
    wrapped[3] = (0, 1, 1, 1)
    wrap_wrong = read(wrapped, make_tree(6), 1)
    assert wrap_wrong == 2  # Vertex 1 is never targeted and stays zero.
    wrap_history = {"name": "local_seal_modulo_two_generation", "initial": [0] * 5,
                    "operations": [
                        {"id": "w0", "kind": "replace", "vertex": 3, "new_value": 1,
                         "call": 0, "return": 10},
                        {"id": "w1", "kind": "replace", "vertex": 4, "new_value": 2,
                         "call": 11, "return": 20},
                        {"id": "r", "kind": "read", "vertex": 0, "result": wrap_wrong,
                         "call": 14, "return": 15}]}
    wrap_verdict = check(wrap_history)
    assert not wrap_verdict["linearizable"]
    return {
        "marker_information": {"vertices": 5, "query_vertex": 1,
            "pending_target": 4, "committed_target": 1,
            "pending_words": pending, "committed_words": committed,
            "identical_view_after_erasing_marker": erased_a, "required_answers": [0, 1]},
        "hidden_root": {"words": hidden_image, "query": 0,
                        "wrong": hidden_wrong, "correct_balancing_value": 1},
        "visible_swap_out_of_scope": {"initial": [3, 1, 2], "swap": [1, 2],
                                      "words": swapped, "query": 1, "wrong": swap_wrong, "correct": 2},
        "wrapped_generation": {"modulus": 2, "words": wrapped,
                               "history": wrap_history, "oracle": wrap_verdict},
    }


def writer_program(case):
    visible = list(case["initial"])
    full = [folded(visible)] + visible
    edges = make_tree(len(full))
    words = [(base, 0, 0, 0) for base in cut_encode(full, edges)]
    images, actions, operations = [tuple(words)], [], []
    generation = 0

    def step(kind, **data):
        actions.append({"kind": kind, **data})
        images.append(tuple(words))

    for identity, (vertex, target) in enumerate(case["replacements"]):
        step("invoke", vertex=vertex, new_value=target)
        call = 10 * len(actions)
        delta = visible[vertex - 1] ^ target
        if delta:
            generation += 1
            path = route(edges, vertex)
            if case.get("seal_first"):
                path = [path[-1]] + path[:-1]
            for edge in path:
                base, previous_delta, _, _ = words[edge]
                sealed = int(edge == vertex - 1)
                words[edge] = base ^ previous_delta, delta, generation, sealed
                step("seal" if sealed else "install", edge=edge, word=list(words[edge]))
        visible[vertex - 1] = target
        step("response")
        operations.append({"id": f"w{identity}", "kind": "replace",
                           "vertex": vertex - 1, "new_value": target,
                           "call": call, "return": 10 * len(actions)})
    return edges, images, actions, operations


def sc_explore(case, cap=100_000):
    edges, images, actions, writes = writer_program(case)
    queries = case["queries"]
    footprints = [ports(edges, vertex) for vertex in queries]
    initial = Reader()  # Local immutable state only; its unused frontier is None.
    queue, parents = deque([initial]), {initial: None}
    histories, transitions, retries = {}, 0, 0

    def push(before, after, event):
        nonlocal transitions
        transitions += 1
        if after not in parents:
            parents[after] = before, event
            queue.append(after)
            if len(parents) > cap:
                raise RuntimeError(f"{case['name']}: exceeds {cap} states")

    def trace(state):
        path = []
        while parents[state] is not None:
            previous, event = parents[state]
            path.append(event)
            state = previous
        return list(reversed(path))

    while queue:
        state = queue.popleft()
        if state.query == len(queries):
            history = {"name": case["name"], "initial": case["initial"], "operations": list(writes) + [
                {"id": f"r{i}", "kind": "read", "vertex": vertex - 1,
                 "result": value, "call": call, "return": response}
                for i, (vertex, value, call, response) in enumerate(state.answers)]}
            if state.answers not in histories:
                verdict = check(history)
                histories[state.answers] = verdict["linearizable"]
                if not verdict["linearizable"]:
                    return {"case": case, "complete_state_space": False,
                            "found_counterexample": True, "states": len(parents),
                            "transitions": transitions, "history": history,
                            "oracle": verdict, "trace": trace(state)}
            continue
        if state.writer < len(actions):
            push(state, replace(state, writer=state.writer + 1),
                 {"actor": "writer", "position": state.writer + 1, **actions[state.writer]})
        q = state.query
        footprint = footprints[q]
        image = images[state.writer]
        event = {"actor": "reader", "query": q, "stage": state.stage,
                 "writer_position": state.writer}
        if state.stage == "invoke":
            successor = replace(state, stage="collect", index=0, words=(),
                                call=10 * state.writer + 2 * q + 1)
        elif state.stage == "collect":
            word = image[footprint[state.index]]
            event.update(edge=footprint[state.index], word=list(word))
            collected = state.words + (word,)
            successor = replace(state, words=collected, index=state.index + 1) \
                if len(collected) < len(footprint) else \
                replace(state, words=collected, index=0,
                        stage="validate" if case.get("validation", True) else "finish")
        elif state.stage == "validate":
            word = image[footprint[state.index]]
            event.update(edge=footprint[state.index], word=list(word))
            if word != state.words[state.index]:
                retries += 1
                event["retry"] = True
                successor = replace(state, stage="collect", index=0, words=())
            elif state.index + 1 < len(footprint):
                successor = replace(state, index=state.index + 1)
            else:
                successor = replace(state, stage="finish")
        elif state.stage == "finish":
            value = local(state.words)
            event["value"] = value
            answer = queries[q], value, state.call, 10 * state.writer + 2 * q + 2
            successor = Reader(writer=state.writer, query=q + 1,
                               answers=state.answers + (answer,))
        else:
            raise AssertionError(state.stage)
        push(state, successor, event)
    return {"case": case, "complete_state_space": True, "found_counterexample": False,
            "states": len(parents), "transitions": transitions,
            "distinct_abstract_histories": len(histories), "retry_transitions": retries}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--controls-only", action="store_true")
    args = parser.parse_args()
    base = {"initial": [0, 0, 0, 0], "replacements": [(4, 1), (1, 2)], "queries": [1, 4]}
    cases = [
        {**base, "name": "seal_two_visible_reads"},
        {**base, "name": "seal_pause_across_three_repairs",
         "replacements": [(4, 1), (4, 2), (4, 3)], "queries": [1]},
        {**base, "name": "negative_no_validation", "queries": [1],
         "validation": False, "expect_counterexample": True},
        {**base, "name": "negative_seal_first", "queries": [1],
         "seal_first": True, "expect_counterexample": True},
    ]
    receipt = {"schema": 1, "scope": "replacement-only local seal; root unobservable; no cleanup",
               "mode": "controls_only" if args.controls_only else "full",
               "controls": controls(), "coherent": [], "sc": [], "unexpected": [],
               "complete": False, "state_cap_per_sc_case": 100_000,
               "source_sha256": {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                                  for path in (Path(__file__), Path(__file__).with_name("explore_sc.py"),
                                               Path(__file__).with_name("verify_histories.py"))}}

    def save():
        if args.out:
            args.out.write_text(json.dumps(receipt, indent=2) + "\n")

    save()
    if not args.controls_only:
        receipt["coherent"] = coherent_sweep()
        save()
        for case in cases:
            try:
                result = sc_explore(case)
            except RuntimeError as error:
                result = {"case": case, "complete_state_space": False,
                          "found_counterexample": None, "budget_error": str(error)}
            if result["found_counterexample"] != case.get("expect_counterexample", False):
                receipt["unexpected"].append(case["name"])
            receipt["sc"].append(result)
            save()
    receipt["complete"] = not receipt["unexpected"]
    save()
    if not args.out:
        print(json.dumps(receipt, indent=2))
    if receipt["unexpected"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
