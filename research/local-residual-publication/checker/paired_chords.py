#!/usr/bin/env python3
"""Finite coherent-image checks for a static leaf-pair chord construction.

This standard-library model imports no candidate decoder or Rust code. Its two
fixed augmented graphs have one hidden root and one initially zero chord. Each
has a serial writer with fresh generations, no cleanup/abort, and complete
incident-word query footprints. Mixed single/pair requests are checked against
an ordinary visible array at every atomic store. There are no interleaved reader
loads, Rust implementation claims, dynamic chords, or general transactions.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import time
from collections import deque
from pathlib import Path


class CheckFailure(Exception):
    def __init__(self, certificate):
        self.certificate = certificate
        super().__init__(json.dumps(certificate, sort_keys=True))


class BudgetExceeded(Exception):
    pass


def require(condition, **certificate):
    if not condition:
        raise CheckFailure(certificate)


def xor_sum(values):
    value = 0
    for item in values:
        value ^= item
    return value


def tree_edges(n):
    return [(0 if vertex <= 3 else (vertex - 2) // 2, vertex)
            for vertex in range(1, n)]


def route(edges, target):
    """A generic BFS in the original tree; the chord is never a route edge."""
    queue = deque([(0, ())])
    seen = {0}
    while queue:
        vertex, path = queue.popleft()
        if vertex == target:
            return path
        for edge, (left, right) in enumerate(edges):
            neighbor = right if vertex == left else left if vertex == right else None
            if neighbor is not None and neighbor not in seen:
                seen.add(neighbor)
                queue.append((neighbor, path + (edge,)))
    raise CheckFailure({"reason": "disconnected_tree", "target": target})


def encode_tree(labels, edges):
    """Encode by deleting each tree edge and summing its child-side component."""
    result = []
    for removed, (_, child) in enumerate(edges):
        seen, queue = {child}, [child]
        while queue:
            vertex = queue.pop()
            for edge, (left, right) in enumerate(edges):
                if edge == removed:
                    continue
                neighbor = right if vertex == left else left if vertex == right else None
                if neighbor is not None and neighbor not in seen:
                    seen.add(neighbor)
                    queue.append(neighbor)
        require(0 not in seen, reason="encoding_cut_contains_root", edge=removed)
        result.append(xor_sum(labels[vertex] for vertex in seen))
    return result


def footprint(edges, vertex):
    return [edge for edge, endpoints in enumerate(edges) if vertex in endpoints]


def decode_local(image, edges, vertex):
    """Independent max-generation/marker formula over the entire augmented row."""
    words = [image[edge] for edge in footprint(edges, vertex)]
    if not words:
        return 0
    maximum = max(word[2] for word in words)
    sealed = any(word[3] for word in words if word[2] == maximum)
    value = 0
    for base, delta, generation, _ in words:
        value ^= base
        if generation < maximum or sealed:
            value ^= delta
    return value


def committed_projection(image, edges, vertex):
    # Used only between serial repairs, when every installed term is committed.
    return xor_sum(image[edge][0] ^ image[edge][1]
                   for edge in footprint(edges, vertex))


def initial_case(n, pair):
    tree = tree_edges(n)
    require(all(len(footprint(tree, vertex)) == 1 for vertex in pair),
            reason="pair_endpoint_is_not_a_tree_leaf", n=n, pair=pair)
    edges = tree + [tuple(pair)]
    require(max(len(footprint(edges, vertex)) for vertex in range(n)) <= 3,
            reason="degree_budget", n=n, edges=edges)
    visible = [(vertex + 1) % 4 for vertex in range(1, n)]
    labels = (xor_sum(visible), *visible)
    image = tuple((base, 0, 0, 0) for base in encode_tree(labels, tree)) + ((0, 0, 0, 0),)
    return tree, edges, labels, image


def prepare(tree, edges, pair, values, image, request):
    """Produce a finite plan; no generation is reserved before normalization."""
    u, v = pair
    desired = list(values)
    if request["kind"] == "single":
        desired[request["vertex"]] = request["new_value"]
        targets = (request["vertex"],)
    else:
        targets = pair
        for vertex, new_value in zip(pair, request["new_values"]):
            desired[vertex] = new_value
    desired[0] = xor_sum(desired[1:])
    for vertex in targets:
        require(committed_projection(image, edges, vertex) == values[vertex],
                reason="writer_operand_not_committed_value", request=request,
                vertex=vertex, values=values, image=image)
    deltas = {vertex: committed_projection(image, edges, vertex) ^ desired[vertex]
              for vertex in targets}
    changed = [vertex for vertex in targets if deltas[vertex]]
    if not changed:
        return tuple(desired), [], "noop"
    if len(changed) == 1:
        vertex = changed[0]
        return tuple(desired), [(edge, deltas[vertex]) for edge in route(tree, vertex)], "single"
    delta_u, delta_v = deltas[u], deltas[v]
    difference = delta_u ^ delta_v
    if difference == 0:
        return tuple(desired), [(len(tree), delta_u)], "pair_equal"
    path_u, path_v = route(tree, u), route(tree, v)
    # Choose the shorter tree path; a tie uses v. The chord carries the other
    # endpoint's delta. Both endpoint deltas are nonzero in this branch.
    path, chord_delta = (path_u, delta_v) if len(path_u) < len(path_v) else (path_v, delta_u)
    return tuple(desired), [(edge, difference) for edge in path] + [(len(tree), chord_delta)], "pair_unequal"


def install(image, plan, generation):
    """Yield each atomic image. Only the last data write receives the marker."""
    current = list(image)
    require(len({edge for edge, _ in plan}) == len(plan), reason="duplicate_cell_in_generation", plan=plan)
    for position, (edge, delta) in enumerate(plan):
        base, old_delta, old_generation, _ = current[edge]
        require(delta != 0 and old_generation < generation,
                reason="invalid_install", edge=edge, delta=delta,
                old_generation=old_generation, generation=generation)
        sealed = int(position + 1 == len(plan))
        current[edge] = base ^ old_delta, delta, generation, sealed
        yield tuple(current), edge, bool(sealed)


def coverage(edges, before, after, plan):
    residual = [0] * len(before)
    for edge, delta in plan:
        for vertex in edges[edge]:
            residual[vertex] ^= delta
    require(residual == [left ^ right for left, right in zip(before, after)],
            reason="increment_residual", residual=residual, before=before, after=after, plan=plan)
    if plan:
        support = {vertex for vertex in range(1, len(before)) if residual[vertex]}
        require(support <= set(edges[plan[-1][0]]),
                reason="final_cell_does_not_cover_visible_residual", support=sorted(support), plan=plan)


def finite_controls():
    tree, edges, values, initial = initial_case(5, (2, 4))
    pair = (2, 4)
    swap = {"kind": "pair", "new_values": [values[4], values[2]]}
    successor, plan, kind = prepare(tree, edges, pair, values, initial, swap)
    require(kind == "pair_equal" and len(plan) == 1 and plan[0][0] == len(tree),
            reason="swap_did_not_use_one_chord_store", plan=plan)
    coverage(edges, values, successor, plan)
    final = list(install(initial, plan, 1))[-1][0]
    require(all(decode_local(final, edges, vertex) == successor[vertex] for vertex in range(1, 5)),
            reason="one_store_swap_failed", image=final, successor=successor)
    omitted = decode_local(final[:len(tree)], tree, pair[0])
    require(omitted != successor[pair[0]], reason="missing_chord_negative_not_detected")

    normalized = []
    for increments in ((0, 0), (1, 0), (0, 2)):
        request = {"kind": "pair", "new_values": [values[vertex] ^ delta
                    for vertex, delta in zip(pair, increments)]}
        after, normalized_plan, normalized_kind = prepare(tree, edges, pair, values, initial, request)
        coverage(edges, values, after, normalized_plan)
        require(all(edge < len(tree) for edge, _ in normalized_plan),
                reason="degenerate_pair_touched_chord", request=request, plan=normalized_plan)
        images = list(install(initial, normalized_plan, 1)) if normalized_plan else [(initial, None, True)]
        for image, _, committed in images:
            expected = after if committed else values
            require(all(decode_local(image, edges, vertex) == expected[vertex] for vertex in range(1, 5)),
                    reason="normalization_failed", request=request, image=image, expected=expected)
        normalized.append({"deltas": increments, "kind": normalized_kind,
                           "stores": len(normalized_plan), "generation_consumed": bool(normalized_plan)})

    unequal = {"kind": "pair", "new_values": [values[2] ^ 1, values[4] ^ 2]}
    after, good_plan, _ = prepare(tree, edges, pair, values, initial, unequal)
    chord, delta = good_plan[-1]
    early = list(initial)
    early[chord] = (0, delta, 1, 1)
    witnesses = [vertex for vertex in pair
                 if decode_local(early, edges, vertex) not in (values[vertex], after[vertex])]
    require(bool(witnesses), reason="early_seal_negative_not_detected",
            image=early, before=values, after=after)
    witness = witnesses[0]
    return {"equal_delta_swap": {"pair": pair, "before": values[1:], "after": successor[1:],
                                 "plan": plan, "stores": 1},
            "normalization": normalized,
            "negative_omitted_chord": {"vertex": pair[0], "wrong": omitted,
                                       "correct": successor[pair[0]], "image": final},
            "negative_seal_first": {"vertex": witness, "wrong": decode_local(early, edges, witness),
                                    "allowed_old_new": [values[witness], after[witness]],
                                    "image": early, "legal_plan": good_plan}}


def sweep_case(n, pair, budget, digest):
    tree, edges, labels, initial = initial_case(n, pair)
    menu = [{"kind": "single", "vertex": vertex, "new_value": value}
            for vertex in range(1, n) for value in (0, 1, 3)]
    menu += [{"kind": "pair_delta", "deltas": (left, right)}
             for left in (1, 2, 3) for right in (1, 2, 3)]
    require(len(menu) <= 24, reason="request_menu_too_large", size=len(menu))
    counts = {key: 0 for key in ("requests", "single_requests", "pair_requests", "noops",
              "single_modifications", "equal_delta_pairs", "unequal_delta_pairs", "pair_swaps",
              "installation_stores", "tree_stores", "chord_stores", "checked_images",
              "visible_label_checks", "quiescent_projection_checks", "max_stores_per_request")}
    pairs = {left + "->" + right: 0 for left in ("single", "pair") for right in ("single", "pair")}

    def inspect(image, expected, history):
        budget["images"] += 1
        if budget["images"] > budget["max_images"] or time.monotonic() > budget["deadline"]:
            raise BudgetExceeded("coherent-image or elapsed-time limit reached")
        for vertex in range(1, n):
            observed = decode_local(image, edges, vertex)
            require(observed == expected[vertex], reason="visible_value_mismatch", n=n,
                    pair=pair, vertex=vertex, observed=observed, expected=expected,
                    image=image, request_history=history)
        counts["checked_images"] += 1
        counts["visible_label_checks"] += n - 1
        digest.update(json.dumps((n, pair, image, expected), separators=(",", ":")).encode())

    def descend(values, words, generation, remaining, history):
        if not remaining:
            return
        for chosen in menu:
            request = dict(chosen)
            if chosen["kind"] == "pair_delta":
                request = {"kind": "pair", "new_values": [values[vertex] ^ delta
                            for vertex, delta in zip(pair, chosen["deltas"])]}
            counts["requests"] += 1
            counts[request["kind"] + "_requests"] += 1
            if history:
                pairs[history[-1]["kind"] + "->" + request["kind"]] += 1
            after, plan, kind = prepare(tree, edges, pair, values, words, request)
            coverage(edges, values, after, plan)
            next_history = history + [request]
            counts["max_stores_per_request"] = max(counts["max_stores_per_request"], len(plan))
            if not plan:
                counts["noops"] += 1
                inspect(words, values, next_history)
                descend(values, words, generation, remaining - 1, next_history)
                continue
            counts[{"single": "single_modifications", "pair_equal": "equal_delta_pairs",
                    "pair_unequal": "unequal_delta_pairs"}[kind]] += 1
            if request["kind"] == "pair" and after[pair[0]] == values[pair[1]] and after[pair[1]] == values[pair[0]]:
                counts["pair_swaps"] += 1
                require(len(plan) == 1, reason="pair_swap_cost", plan=plan)
            for image, edge, committed in install(words, plan, generation + 1):
                counts["installation_stores"] += 1
                counts["chord_stores" if edge == len(tree) else "tree_stores"] += 1
                inspect(image, after if committed else values, next_history)
            for vertex in range(n):
                require(committed_projection(image, edges, vertex) == after[vertex],
                        reason="completed_projection_mismatch", n=n, vertex=vertex,
                        image=image, expected=after, request_history=next_history)
            counts["quiescent_projection_checks"] += n
            descend(after, image, generation + 1, remaining - 1, next_history)

    inspect(initial, labels, [])
    descend(labels, initial, 0, 2, [])
    require(counts["requests"] == len(menu) + len(menu) ** 2,
            reason="incomplete_request_prefix_enumeration", counts=counts)
    return {"vertices": n, "hidden_root": 0, "leaf_pair": pair, "edges": edges,
            "initial_visible": labels[1:], "request_depth": 2, "request_menu_size": len(menu),
            "single_new_values": [0, 1, 3], "pair_nonzero_deltas": [1, 2, 3],
            "pair_tree_path_choice": "shorter endpoint path; ties use second endpoint",
            "nonfinal_install_order": "root to selected target", "counts": counts,
            "two_request_kind_sequences": pairs, "complete_request_space": True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--seconds", type=float, default=10.0)
    parser.add_argument("--max-images", type=int, default=20_000)
    args = parser.parse_args()
    receipt = {"schema": 1, "scope": "fixed n5/n6 static single leaf-pair chord; coherent images only",
               "reader_interleavings": False, "rust_implementation_checked": False,
               "dynamic_chords": False, "serial_writer": True, "fresh_generations": True,
               "hidden_root_observable": False, "cleanup_or_abort": False,
               "controls": {}, "cases": [], "unexpected": [], "complete": False,
               "limits": {"seconds": args.seconds, "max_images": args.max_images},
               "source_sha256": {Path(__file__).name: hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}}
    digest = hashlib.sha256()
    budget = {"images": 0, "max_images": args.max_images, "deadline": time.monotonic() + args.seconds}

    def save():
        receipt["checked_images_so_far"] = budget["images"]
        if args.out:
            args.out.write_text(json.dumps(receipt, indent=2) + "\n")

    save()
    try:
        receipt["controls"] = finite_controls()
        save()
        for n, pair in ((5, (2, 4)), (6, (4, 5))):
            receipt["cases"].append(sweep_case(n, pair, budget, digest))
            save()
        receipt["complete"] = True
        receipt["coherent_image_sha256"] = digest.hexdigest()
    except CheckFailure as error:
        receipt["unexpected"].append(error.certificate)
    except BudgetExceeded as error:
        receipt["budget_error"] = str(error)
    save()
    if not args.out:
        print(json.dumps(receipt, indent=2))
    if not receipt["complete"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
