#!/usr/bin/env python3
"""Finite boundary-cleanup sweep against direct logical arrays.

Sequences use arbitrary endpoint pairs up to the explicit finite depth. This
is not a proof for unbounded sequences; the separate inductive proof must be
reviewed for that claim. Only generic graph helpers come from the SC explorer.
"""

from __future__ import annotations

import argparse
import hashlib
import itertools
import json
from pathlib import Path

from explore_sc import cut_encode, folded, make_tree, path_vertices


def query(words, incident, offset, committed, settled=True):
    selected = [words[edge] for edge in incident]
    maximum = max(word[2] for word in selected)
    certificate = settled and any(generation == maximum and delta == 0
                                  for _, delta, generation in selected)
    older = folded(delta for _, delta, generation in selected if generation < maximum)
    residual = folded(delta for _, delta, generation in selected if generation == maximum)
    needs_gate = residual != 0 and not certificate
    result = offset ^ folded(base for base, _, _ in selected) ^ older
    if certificate or (needs_gate and committed >= maximum):
        result ^= residual
    return result, needs_gate


def routes(edges, n, ordering):
    result = {}
    for a, b in itertools.combinations(range(n), 2):
        if ordering == "ordered":
            vertices = path_vertices(edges, a, b)
            route = [next(i for i, edge in enumerate(edges) if set(edge) == {u, v})
                     for u, v in zip(vertices, vertices[1:])]
        else:
            route = []
            u, v = a, b
            while u != v:
                child = max(u, v)
                edge, (parent, _) = next((i, edge) for i, edge in enumerate(edges)
                                        if edge[1] == child)
                route.append(edge)
                if child == u:
                    u = parent
                else:
                    v = parent
        cleanup = [edge for edge in route if a in edges[edge] or b in edges[edge]]
        assert 1 <= len(cleanup) <= 2
        result[a, b] = route, cleanup
    return result


def sweep(n, depth, ordering):
    edges = make_tree(n)
    initial = tuple(1 << i for i in range(n))
    offset = folded(initial)
    incident = [[edge for edge, pair in enumerate(edges) if v in pair] for v in range(n)]
    choices = routes(edges, n, ordering)
    counts = {"n": n, "depth": depth, "ordering": ordering, "repairs": 0,
              "checked_images": 0, "vertex_checks": 0, "quiescent_images": 0,
              "max_gate_vertices": 0, "max_cleanup_stores": 0,
              "max_path_stores": 0}

    def verify(words, labels, committed, quiet):
        gates = []
        for vertex in range(n):
            actual, gate = query(words, incident[vertex], offset if vertex == 0 else 0, committed)
            if actual != labels[vertex]:
                raise AssertionError({"reason": "incorrect label", "n": n,
                                      "vertex": vertex, "actual": actual,
                                      "expected": labels[vertex], "words": words,
                                      "committed": committed})
            if gate:
                gates.append(vertex)
        counts["checked_images"] += 1
        counts["vertex_checks"] += n
        counts["max_gate_vertices"] = max(counts["max_gate_vertices"], len(gates))
        assert len(gates) <= (2 if ordering == "ordered" else 4)
        if quiet:
            assert not gates, {"reason": "quiescent gate remains", "gates": gates}
            counts["quiescent_images"] += 1

    def descend(labels, words, generation):
        if generation > depth:
            return
        for (a, b), (route, cleanup) in choices.items():
            delta = labels[a] ^ labels[b]
            assert delta
            image = list(words)
            after = list(labels)
            after[a], after[b] = after[b], after[a]
            for edge in route:
                base, previous_delta, previous_generation = image[edge]
                assert previous_generation < generation
                image[edge] = (base ^ previous_delta, delta, generation)
                verify(image, labels, generation - 1, False)
            verify(image, after, generation, False)  # one global commit store
            for edge in cleanup:
                base, previous_delta, _ = image[edge]
                image[edge] = (base ^ previous_delta, 0, generation)
                verify(image, after, generation, False)
            verify(image, after, generation, True)
            counts["repairs"] += 1
            counts["max_cleanup_stores"] = max(counts["max_cleanup_stores"], len(cleanup))
            counts["max_path_stores"] = max(counts["max_path_stores"], len(route))
            descend(tuple(after), tuple(image), generation + 1)

    words = tuple((value, 0, 0) for value in cut_encode(initial, edges))
    verify(words, initial, 0, True)
    descend(initial, words, 1)
    pairs = n * (n - 1) // 2
    assert counts["repairs"] == sum(pairs ** d for d in range(1, depth + 1))
    return counts


def witnesses():
    # n5 path 2--0--1--4: cleaning only the two endpoint edges leaves an active
    # middle edge. Its neighboring settled words prove that generation 1
    # committed. Without using that witness, the result is still correct when
    # a frontier is loaded, but the claimed gate-free cost fails at 0 and 1.
    edges = make_tree(5)
    before = [1, 2, 4, 8, 15]
    image = [(value, 0, 0) for value in cut_encode(before, edges)]
    route, cleanup = routes(edges, 5, "ordered")[2, 4]
    for edge in route:
        base, _, _ = image[edge]
        image[edge] = (base, 11, 1)
    for edge in cleanup:
        base, delta, generation = image[edge]
        image[edge] = (base ^ delta, 0, generation)
    gate_vertices = [v for v in range(5)
                     if query(image, [e for e, pair in enumerate(edges) if v in pair],
                              0, 1, settled=False)[1]]
    assert gate_vertices == [0, 1]

    # Abort is deliberately outside the model. Reusing the committed stable
    # format to restore just one old edge makes delta=0 a false phase witness.
    aborted = [(2, 0, 1), (3, 1, 1)]
    wrong, gate = query(aborted, [0, 1], 0, 0)
    assert wrong == 0 and not gate
    return {"omit_settled_witness_cost_control": {
                "before": before, "swap": [2, 4], "words_after_boundary_cleanup": image,
                "gate_vertices_without_witness": gate_vertices,
                "semantic_failure": False},
            "abort_reusing_committed_format": {
                "tree_edges": [(0, 1), (0, 2)], "labels_before": [1, 2, 3],
                "pending_swap": [1, 2], "committed": 0, "words_after_one_abort_restore": aborted,
                "vertex": 0, "wrong_result": wrong, "required_result": 1,
                "out_of_model_operation": "clear delta before commit while retaining its generation"}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--min-n", type=int, default=3)
    parser.add_argument("--max-n", type=int, default=9)
    parser.add_argument("--depth", type=int, default=3)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if not 3 <= args.min_n <= args.max_n <= 16 or not 1 <= args.depth <= 4:
        raise ValueError("explicit finite scope requires 3 <= n <= 16 and depth 1..4")
    receipt = {"schema": 1, "scope": "boundary cleanup, no abort, fresh generations, scalar snapshots",
               "complete": False, "min_n": args.min_n, "max_n": args.max_n,
               "depth": args.depth, "results": [], "controls": witnesses(),
               "source_sha256": {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                                  for path in (Path(__file__), Path(__file__).with_name("explore_sc.py"))}}

    def save():
        if args.out:
            args.out.write_text(json.dumps(receipt, indent=2) + "\n")

    save()  # A budget interruption leaves a clearly marked partial receipt.
    for n in range(args.min_n, args.max_n + 1):
        for ordering in ("ordered", "two_ended"):
            receipt["results"].append(sweep(n, args.depth, ordering))
            save()
    receipt["complete"] = True
    save()
    if not args.out:
        print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
