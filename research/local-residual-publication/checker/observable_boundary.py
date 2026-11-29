#!/usr/bin/env python3
"""Finite visible replacements with one hidden balancing coordinate.

Only generic tree helpers are shared with earlier checkers. This scalar decoder
is independently written against the prepared replacement transition; expected
labels come from a direct logical array, including the hidden coordinate.
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

from explore_sc import cut_encode, folded, make_tree, path_vertices


def point(image, edges, vertex):
    ports = [i for i, pair in enumerate(edges) if vertex in pair]
    maximum = max(image[i][2] for i in ports)
    value = folded(image[i][0] for i in ports)
    value ^= folded(image[i][1] for i in ports if image[i][2] < maximum)
    residual = folded(image[i][1] for i in ports if image[i][2] == maximum)
    if residual == 0:
        return value, 0
    if any(image[i][2] == maximum and image[i][1] == 0 for i in ports):
        return value ^ residual, 0
    anchor = next(image[i][3] for i in ports if image[i][2] == maximum)
    extra = int(anchor not in ports)
    committed = image[anchor][2] >= maximum
    return value ^ (residual if committed else 0), extra


def route(edges, hidden, visible, ordering):
    path = path_vertices(edges, hidden, visible)
    ordered = [next(i for i, pair in enumerate(edges) if set(pair) == {u, v})
               for u, v in zip(path, path[1:])]
    anchor = ordered[-1]
    if ordering == "ordered":
        return ordered, anchor
    remaining, a, b = [], hidden, visible
    while a != b:
        child = max(a, b)
        edge, (parent, _) = next((i, pair) for i, pair in enumerate(edges) if pair[1] == child)
        if edge != anchor:
            remaining.append(edge)
        if a == child:
            a = parent
        else:
            b = parent
    return remaining + [anchor], anchor


def sweep(n, hidden, ordering, depth):
    edges = make_tree(n)
    visible = [v for v in range(n) if v != hidden]
    initial = [(v + 1) % 4 for v in range(n)]
    initial[hidden] = folded(initial[v] for v in visible)
    assert folded(initial) == 0
    initial_words = tuple((base, 0, 0, 0) for base in cut_encode(initial, edges))
    routes = {v: route(edges, hidden, v, ordering) for v in visible}
    counts = {"vertices": n, "hidden_vertex": hidden, "ordering": ordering,
              "request_depth": depth, "requests": 0, "nontrivial_replacements": 0,
              "noops": 0, "installation_stores": 0, "settlement_stores": 0,
              "checked_images": 0, "scalar_answers": 0, "quiescent_images": 0,
              "max_path_length": 0, "max_visible_extra_anchor_vertices": 0,
              "max_hidden_extra_anchor_reads": 0}

    def inspect(image, expected, quiescent):
        assert expected[hidden] == folded(expected[v] for v in visible)
        gates = []
        for v in range(n):
            actual, extra = point(image, edges, v)
            assert actual == expected[v], {"n": n, "hidden": hidden, "ordering": ordering,
                                           "vertex": v, "actual": actual, "expected": expected,
                                           "words": image}
            if v == hidden:
                counts["max_hidden_extra_anchor_reads"] = max(
                    counts["max_hidden_extra_anchor_reads"], extra)
            elif extra:
                gates.append(v)
        counts["checked_images"] += 1
        counts["scalar_answers"] += n
        counts["max_visible_extra_anchor_vertices"] = max(
            counts["max_visible_extra_anchor_vertices"], len(gates))
        if hidden == 0:
            assert len(gates) <= 1
        elif ordering == "ordered":
            assert len(gates) <= 2
        else:
            assert len(gates) <= 4
        if quiescent:
            assert not gates, {"reason": "visible quiescent anchor load", "gates": gates}
            counts["quiescent_images"] += 1

    def descend(labels, words, generation, remaining):
        if remaining == 0:
            return
        for v in visible:
            for target in range(4):
                counts["requests"] += 1
                delta = labels[v] ^ target
                if delta == 0:
                    counts["noops"] += 1
                    inspect(words, labels, True)
                    descend(labels, words, generation, remaining - 1)
                    continue
                new_generation = generation + 1
                path, anchor = routes[v]
                counts["max_path_length"] = max(counts["max_path_length"], len(path))
                target_labels = list(labels)
                target_labels[v] = target
                target_labels[hidden] ^= delta
                image = list(words)
                for edge in path:
                    base, previous_delta, previous_generation, _ = image[edge]
                    assert previous_generation < new_generation
                    image[edge] = (base ^ previous_delta, delta, new_generation, anchor)
                    counts["installation_stores"] += 1
                    inspect(image, target_labels if edge == anchor else labels, False)
                # There is no cleanup or extra commit store between these states.
                inspect(image, target_labels, True)
                counts["nontrivial_replacements"] += 1
                descend(tuple(target_labels), tuple(image), new_generation, remaining - 1)

    inspect(initial_words, initial, True)
    descend(tuple(initial), initial_words, 0, depth)
    choices = 4 * (n - 1)
    assert counts["requests"] == sum(choices ** d for d in range(1, depth + 1))
    assert counts["noops"] + counts["nontrivial_replacements"] == counts["requests"]
    return counts


def hidden_cost_control():
    # The root is not public. A target at depth two has a nonincident anchor
    # for the hidden root, but every visible query is local after replacement.
    edges = make_tree(5)
    before = [0, 2, 3, 0, 1]
    assert folded(before) == 0
    image = [(base, 0, 0, 0) for base in cut_encode(before, edges)]
    path, anchor = route(edges, 0, 4, "two_ended")
    for edge in path:
        image[edge] = (image[edge][0], 3, 1, anchor)
    results = [point(image, edges, vertex) for vertex in range(5)]
    assert [value for value, _ in results] == [3, 2, 3, 0, 2]
    assert [extra for _, extra in results] == [1, 0, 0, 0, 0]
    return {"initial": before, "hidden_vertex": 0, "visible_replacement": [4, 2],
            "path_edge_order": path, "anchor": anchor, "final_words": image,
            "decoded_labels": [value for value, _ in results],
            "extra_anchor_loads_by_vertex": [extra for _, extra in results],
            "refuted_claim": "all vertices, including the hidden one, always have zero extra loads"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--min-n", type=int, default=3)
    parser.add_argument("--max-n", type=int, default=9)
    parser.add_argument("--depth", type=int, default=2)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if not 3 <= args.min_n <= args.max_n <= 9 or not 1 <= args.depth <= 2:
        raise ValueError("frozen finite budget: n=3..9, request depth=1..2")
    receipt = {"schema": 1, "scope": "fixed capacity scalar replacements; hidden balancing coordinate; no settlement",
               "complete": False, "target_values": [0, 1, 2, 3],
               "hidden_coordinate_policy": "root and final vertex only",
               "results": [], "hidden_cost_control": hidden_cost_control(),
               "source_sha256": {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                                  for path in (Path(__file__), Path(__file__).with_name("explore_sc.py"))}}

    def save():
        if args.out:
            args.out.write_text(json.dumps(receipt, indent=2) + "\n")

    save()
    for n in range(args.min_n, args.max_n + 1):
        for hidden in (0, n - 1):
            for ordering in ("ordered", "two_ended"):
                receipt["results"].append(sweep(n, hidden, ordering, args.depth))
                save()
    receipt["complete"] = True
    save()
    if not args.out:
        print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
