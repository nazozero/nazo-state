#!/usr/bin/env python3
"""Independent finite incidence/cover/anchor check; no candidate imports."""

import argparse
from functools import lru_cache
from itertools import permutations, product
import json


def parent(v):
    return 0 if v <= 3 else (v - 2) // 2


def topology(n):
    edges = [(parent(v), v) for v in range(1, n)]
    rows = [[e for e, ends in enumerate(edges) if v in ends] for v in range(n)]
    return edges, rows


def xor(xs):
    result = 0
    for value in xs:
        result ^= value
    return result


def encode(labels):
    edge_values = list(labels[1:])
    for v in range(len(labels) - 1, 0, -1):
        if parent(v):
            edge_values[parent(v) - 1] ^= edge_values[v - 1]
    return edge_values


def covers_and_matching(edges, q, rows, counts):
    support = [e for e, d in enumerate(q) if d]
    residual = {v for v, row in enumerate(rows) if xor(q[e] for e in row)}
    assert support and residual
    best = None
    for bits in range(1 << len(support)):
        selected = {support[i] for i in range(len(support)) if bits >> i & 1}
        covered = {v for e in selected for v in edges[e]}
        counts["cover_subsets"] += 1
        if residual <= covered and (best is None or len(selected) < len(best)):
            best = selected
    assert best is not None
    residual_vertices = tuple(sorted(residual))
    position = {v: i for i, v in enumerate(residual_vertices)}
    adjacency = [0] * len(residual_vertices)
    for e in support:
        u, v = edges[e]
        if u in residual and v in residual:
            adjacency[position[u]] |= 1 << position[v]
            adjacency[position[v]] |= 1 << position[u]

    @lru_cache(None)
    def matching(mask):
        if not mask:
            return 0
        first = mask & -mask
        i = first.bit_length() - 1
        remaining = mask ^ first
        result = matching(remaining)
        neighbors = adjacency[i] & remaining
        while neighbors:
            neighbor = neighbors & -neighbors
            result = max(result, 1 + matching(remaining ^ neighbor))
            neighbors ^= neighbor
        return result

    nu = matching((1 << len(residual)) - 1)
    assert len(best) == len(residual) - nu
    counts["cover_matching_equalities"] += 1
    counts["maximum_logical_write_width"] = max(counts["maximum_logical_write_width"], len(residual))
    return sorted(best)


def read_vertex(words, rows, v, affine):
    row = rows[v]
    if not row:
        return affine, 0
    maximum = max(words[e][2] for e in row)
    projected = (affine if v == 0 else 0) ^ xor(words[e][0] ^ words[e][1] for e in row)
    residual = xor(words[e][1] for e in row if words[e][2] == maximum)
    settled = any(words[e][2] == maximum and words[e][1] == 0 for e in row)
    if not residual or settled:
        return projected, 0
    anchors = {words[e][3] for e in row if words[e][2] == maximum}
    assert len(anchors) == 1
    anchor = anchors.pop()
    phase = words[anchor][2] >= maximum
    return projected ^ (0 if phase else residual), int(anchor not in row)


def semantic_labels(words, rows, affine):
    evaluated = [b ^ (d if words[a][2] >= g else 0) if d else b for b, d, g, a in words]
    return [(affine if v == 0 else 0) ^ xor(evaluated[e] for e in row)
            for v, row in enumerate(rows)]


def apply_update(words, old, target, q, generation, edges, rows, counts):
    cover = covers_and_matching(edges, q, rows, counts)
    anchor = cover[0]
    support = [e for e, delta in enumerate(q) if delta]
    affine = xor(old)
    assert affine == xor(target)
    assert semantic_labels(words, rows, affine) == old
    stores = 0

    def inspect(expected):
        assert semantic_labels(words, rows, affine) == expected
        for v, value in enumerate(expected):
            actual, _ = read_vertex(words, rows, v, affine)
            assert actual == value
            counts["split_vertex_checks"] += 1

    order = [e for e in support if e != anchor]
    if generation % 2:
        order.reverse()
    for e in order + [anchor]:
        b, d, _, _ = words[e]
        words[e] = (b ^ d, q[e], generation, anchor)
        stores += 1
        inspect(target if e == anchor else old)
    for e in cover[1:]:
        b, d, g, a = words[e]
        words[e] = (b ^ d, 0, g, a)
        stores += 1
        inspect(target)
    assert stores == len(support) + len(cover) - 1
    for v, value in enumerate(target):
        actual, additional = read_vertex(words, rows, v, affine)
        assert actual == value and additional == 0
        counts["settled_vertex_checks"] += 1
    counts["updates"] += 1
    counts["stores"] += stores


def counter():
    return {"updates": 0, "stores": 0, "cover_subsets": 0,
            "cover_matching_equalities": 0, "split_vertex_checks": 0,
            "settled_vertex_checks": 0, "maximum_logical_write_width": 0}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--max-n", type=int, default=8)
    parser.add_argument("--perm-max", type=int, default=7)
    args = parser.parse_args()
    assert 2 <= args.max_n <= 9 and 2 <= args.perm_max <= 8
    weighted = counter()
    for n in range(2, args.max_n + 1):
        edges, rows = topology(n)
        for q in product(range(4), repeat=n - 1):
            if not any(q):
                continue
            old = [0] * n
            target = [xor(q[e] for e in row) for row in rows]
            words = [(0, 0, 0, 0) for _ in edges]
            apply_update(words, old, target, q, 1, edges, rows, weighted)

    exact_identity = counter()
    for n in range(2, args.perm_max + 1):
        edges, rows = topology(n)
        old = list(range(n))
        words = [(b, 0, 0, 0) for b in encode(old)]
        generation = 0
        for target_tuple in permutations(range(n)):
            target = list(target_tuple)
            if target == old:
                continue
            generation += 1
            assert generation <= 65_535
            old_edges, new_edges = encode(old), encode(target)
            q = [a ^ b for a, b in zip(old_edges, new_edges)]
            apply_update(words, old, target, q, generation, edges, rows, exact_identity)
            assert sorted(target) == list(range(n))
            old = target

    # Negative control: anchor before the other updated edge exposes a ghost.
    edges, rows = topology(3)
    words = [(2, 1, 1, 0), (3, 0, 0, 0)]
    ghost, _ = read_vertex(words, rows, 0, 0)
    assert ghost == 0 and ghost != 1
    print(json.dumps({"schema": 1, "weighted_scalar_max_n": args.max_n,
        "weighted_scalar_updates": weighted,
        "distinct_handle_permutation_max_n": args.perm_max,
        "distinct_handle_permutation_updates": exact_identity,
        "negative_control": {"initial_labels": [1, 2, 3], "swap": [2, 1],
            "anchor_written_first": 0, "queried_vertex": 0,
            "ghost": ghost, "required_unchanged_value": 1},
        "scope": "finite independent scalar checks; no Rust batch implementation or native lifecycle proof"},
        indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
