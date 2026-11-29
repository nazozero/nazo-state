#!/usr/bin/env python3
"""Independent finite algebra/graph checks; no timing or hardware claims.

All matrices are enumerated up to row permutation. The filter uses only binary
rank and parity, then compares brute-force repair equations with graph costs.
Rows are distinct: for n>=3 this follows from image=the zero-sum hyperplane.
"""
import hashlib
import itertools as it
import json
from pathlib import Path


def rank(rows):
    pivots = {}
    for row in rows:
        while row:
            p = row.bit_length() - 1
            if p in pivots:
                row ^= pivots[p]
            else:
                pivots[p] = row
                break
    return len(pivots)


def dot(a, b):
    return (a & b).bit_count() & 1


def endpoints(row):
    out = [i + 1 for i in range(row.bit_length()) if row >> i & 1]
    return (0, out[0]) if len(out) == 1 else tuple(out)


def component(start, edges):
    seen = {start}
    pending = [start]
    while pending:
        v = pending.pop()
        for a, b in edges:
            other = b if a == v else a if b == v else None
            if other is not None and other not in seen:
                seen.add(other)
                pending.append(other)
    return seen


def matrix_audit():
    receipts = []
    total_pairs = 0
    for n in range(3, 7):
        for m in (n - 1, n):
            possible = [1 << i for i in range(m)]
            possible += [(1 << i) | (1 << j) for i in range(m) for j in range(i + 1, m)]
            scanned = accepted = grounded = ungrounded = pairs = 0
            hist = {}
            for rows in it.combinations(possible, n):
                scanned += 1
                xor = 0
                for row in rows:
                    xor ^= row
                if xor != 0 or rank(rows) != n - 1:
                    continue
                accepted += 1
                edges = [endpoints(r) for r in rows]
                active = set(it.chain.from_iterable(edges))
                assert len(active) == n
                assert len(component(next(iter(active)), edges)) == n
                assert all(sum(v in e for e in edges) == 2 for v in active)
                is_grounded = 0 in active
                if is_grounded:
                    grounded += 1
                else:
                    ungrounded += 1
                maxima = 0
                # Direct equation enumeration does not consult graph structure.
                solutions = {}
                for u in range(1 << m):
                    rhs = sum(dot(row, u) << k for k, row in enumerate(rows))
                    solutions[rhs] = min(solutions.get(rhs, m + 1), u.bit_count())
                for i, j in it.combinations(range(n), 2):
                    brute = solutions[(1 << i) | (1 << j)]
                    remaining = [e for k, e in enumerate(edges) if k not in (i, j)]
                    a = component(next(iter(active)), remaining)
                    b = active - a
                    assert a and b
                    if is_grounded:
                        predicted = len(b if 0 in a else a)
                    else:
                        predicted = min(len(a), len(b))
                    assert brute == predicted, (n, m, rows, i, j, brute, predicted)
                    maxima = max(maxima, brute)
                    pairs += 1
                assert maxima == (n - 1 if is_grounded else n // 2)
                hist[maxima] = hist.get(maxima, 0) + 1
            total_pairs += pairs
            receipts.append(dict(n=n, m=m, row_sets=scanned, accepted=accepted,
                                 grounded=grounded, ungrounded=ungrounded,
                                 swaps_checked=pairs, maximum_histogram=hist))
    return dict(cases=receipts, total_swaps_checked=total_pairs)


def tree_encoder(x):
    n = len(x)
    s = 0
    for value in x:
        s ^= value
    # Vertex 0 is root. Edge (i-1)//2 -- i has stored coordinate i-1.
    work = list(x)
    work[0] ^= s
    z = [0] * (n - 1)
    for i in reversed(range(1, n)):
        z[i - 1] = work[i]
        work[(i - 1) // 2] ^= work[i]
    assert work[0] == 0
    return s, z


def tree_decode(s, z):
    x = [0] * (len(z) + 1)
    x[0] = s
    for i, value in enumerate(z, 1):
        x[i] ^= value
        x[(i - 1) // 2] ^= value
    return x


def path_edges(i, j):
    a, b = [], []
    while i != j:
        if i > j:
            a.append(i - 1)
            i = (i - 1) // 2
        else:
            b.append(j - 1)
            j = (j - 1) // 2
    return a + b


def tree_audit():
    receipts = []
    for n in range(3, 8):
        rows = [0] * n
        for i in range(1, n):
            rows[i] |= 1 << (i - 1)
            rows[(i - 1) // 2] |= 1 << (i - 1)
        assert rank(rows) == n - 1
        assert max(r.bit_count() for r in rows) <= 3
        states = swaps = 0
        max_changes = 0
        for x in it.permutations(range(n)):
            s, z = tree_encoder(x)
            assert tree_decode(s, z) == list(x)
            states += 1
            for i, j in it.combinations(range(n), 2):
                y = list(x)
                y[i], y[j] = y[j], y[i]
                expected_s, expected = tree_encoder(y)
                actual = list(z)
                path = path_edges(i, j)
                for e in path:
                    actual[e] ^= x[i] ^ x[j]
                assert actual == expected and s == expected_s
                assert tree_decode(s, actual) == y
                max_changes = max(max_changes, len(path))
                swaps += 1
        assert max_changes <= 2 * (n.bit_length() - 1)
        receipts.append(dict(n=n, permutations=states, swaps=swaps,
                             maximum_probes=max(r.bit_count() for r in rows),
                             maximum_swap_changes=max_changes))
    return receipts


def negative_controls():
    # Rank n direct array: two changed cells with one probe, outside theorem.
    n = 6
    direct = [1 << i for i in range(n)]
    assert rank(direct) == n
    assert all(((1 << i) | (1 << j)).bit_count() == 2 for i, j in it.combinations(range(n), 2))
    # n=4 star: three-probe center with all swaps requiring <=2 cells.
    star = [0b111, 0b001, 0b010, 0b100]
    brute = {sum(dot(r, u) << i for i, r in enumerate(star)): u.bit_count() for u in range(8)}
    assert rank(star) == 3
    assert max(brute[(1 << i) | (1 << j)] for i, j in it.combinations(range(4), 2)) == 2
    return dict(rank_n_direct_array="passes", three_probe_four_label_star="passes")


if __name__ == "__main__":
    out = dict(schema=1, source_sha256=hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
               scope="finite algebraic verification, not timing or a formal proof kernel",
               matrix_audit=matrix_audit(), tree_audit=tree_audit(), negative_controls=negative_controls())
    print(json.dumps(out, indent=2, sort_keys=True))
