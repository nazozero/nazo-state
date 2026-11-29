#!/usr/bin/env python3
"""Independent finite field rank check for the proposed four-unavailable code.

No gain-graph implementation, graph-cut code, or active researcher search is
imported. Work is fixed: H=3..6 over F257 and integer formula checks to label32.
"""
from fractions import Fraction
import hashlib
from itertools import combinations, permutations
import json
from math import isqrt
from pathlib import Path
import argparse


def rank_mod(columns, h, prime):
    matrix = [[col[i] % prime for col in columns] for i in range(h)]
    rank = 0
    for j in range(len(columns)):
        pivot = next((i for i in range(rank, h) if matrix[i][j]), None)
        if pivot is None:
            continue
        matrix[rank], matrix[pivot] = matrix[pivot], matrix[rank]
        inv = pow(matrix[rank][j], -1, prime)
        matrix[rank] = [(x * inv) % prime for x in matrix[rank]]
        for i in range(h):
            if i != rank:
                factor = matrix[i][j]
                matrix[i] = [(x - factor * y) % prime
                             for x, y in zip(matrix[i], matrix[rank])]
        rank += 1
    return rank


def rank_rational(matrix):
    a = [[Fraction(x) for x in row] for row in matrix]
    rank = 0
    for j in range(len(a[0])):
        pivot = next((i for i in range(rank, len(a)) if a[i][j]), None)
        if pivot is None:
            continue
        a[rank], a[pivot] = a[pivot], a[rank]
        div = a[rank][j]
        a[rank] = [x / div for x in a[rank]]
        for i in range(len(a)):
            if i != rank:
                factor = a[i][j]
                a[i] = [x - factor * y for x, y in zip(a[i], a[rank])]
        rank += 1
    return rank


def encoding(h, alpha=3, prime=257):
    pairs, cols = [], []
    for u, v in combinations(range(1, h + 1), 2):
        c = [0] * h
        c[u - 1] = 1
        c[v - 1] = -pow(alpha, u * v, prime) % prime
        pairs.append((u, v))
        cols.append(c)
    return pairs, cols


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    prime, alpha = 257, 3
    # Elementary primality and order checks, not assumptions imported from a
    # finite-field package.
    assert all(prime % d for d in range(2, 17))
    order = next(k for k in range(1, prime) if pow(alpha, k, prime) == 1)
    assert order == 256
    integer_triangles = integer_four_cycles = 0
    exponent = lambda u, v: u * v
    for a, b, c in combinations(range(1, 33), 3):
        actual = exponent(a, b) + exponent(b, c) - exponent(a, c)
        formula = a * b + c * (b - a)
        assert actual == formula and 0 < formula < 3 * c * c
        integer_triangles += 1
    for a, b, c, d in combinations(range(1, 33), 4):
        actual = [exponent(a, b) + exponent(b, c) + exponent(c, d) - exponent(a, d),
                  exponent(a, b) + exponent(b, d) - exponent(c, d) - exponent(a, c),
                  exponent(a, c) - exponent(b, c) + exponent(b, d) - exponent(a, d)]
        formulas = [a*b + b*c + d*(c-a),
                    (b-c)*(a+d), (a-b)*(c-d)]
        assert actual == formulas
        assert all(0 < abs(e) < 3 * d * d for e in actual)
        integer_four_cycles += 3

    five_cycle_exponents = []
    for order_vertices in permutations(range(2, 6)):
        if order_vertices[0] > order_vertices[-1]:
            continue
        cycle = [1, *order_vertices, 1]
        signed = sum((1 if u < v else -1) * exponent(u, v)
                     for u, v in zip(cycle, cycle[1:]))
        assert 0 < abs(signed) < 75
        five_cycle_exponents.append(signed)
    assert five_cycle_exponents == [35, -1, 8, 12, 5, -23, 20, -17, 12, 12, 12, -9]
    cost_bound_cases = 0
    for h in range(3, 257):
        for k in range(1, h + 1):
            z_bound = (k - 1 if k <= 4 or h == 5
                       else isqrt(k * k * (k - 1)) // 2)
            cost_lower = k*h - k*(k-1)//2 - z_bound - 1
            m = min(k, 4)
            candidate = m*h - m*(m+1)//2
            assert cost_lower >= candidate, (h, k, cost_lower, candidate)
            cost_bound_cases += 1
        if h >= 7:
            t = h - 7
            assert ((h*h - 7*h + 18)**2 - h*h*(h-1)
                    == t**4 + 13*t**3 + 65*t*t + 119*t + 30)

    profiles, witnesses = [], []
    rank_cases = path_cases = 0
    for h in range(3, 7):
        assert order > 3 * h * h
        pairs, cols = encoding(h)
        counts = {}
        for size in range(1, min(4, len(cols)) + 1):
            cases = 0
            for indices in combinations(range(len(cols)), size):
                rank = rank_mod([cols[i] for i in indices], h, prime)
                assert rank == size, (h, indices, rank)
                cases += 1
            counts[size] = cases
            rank_cases += cases
        pair_to_col = {pair: col for pair, col in zip(pairs, cols)}

        def gain(u, v):
            col = pair_to_col[tuple(sorted((u, v))) ]
            return -col[v - 1] * pow(col[u - 1], -1, prime) % prime

        for u, v in pairs:
            values = [gain(u, v)]
            values += [gain(u, w) * gain(w, v) % prime
                       for w in range(1, h + 1) if w not in (u, v)]
            assert len(set(values)) == h - 1 and 0 not in values
            path_cases += 1
        profiles.append({"h": h, "raws": len(cols), "rank_counts_by_size": counts,
                         "minimum_required_order_exclusive": 3*h*h,
                         "observed_alpha_order": order})
        if h in [4, 6]:
            witnesses.append({"h": h, "pairs": pairs, "columns": cols})

    _, balanced_cols = encoding(4, alpha=1)
    triangle_indices = [0, 1, 3]  # edges12,13,23
    triangle_rank = rank_mod([balanced_cols[i] for i in triangle_indices], 4, prime)
    assert triangle_rank == 2
    pairs4, cols4 = encoding(4)
    five_indices = [0, 1, 2, 3, 4]
    five_rank = rank_mod([cols4[i] for i in five_indices], 4, prime)
    assert five_rank == 4

    equality = []
    for h in [4, 5]:
        pairs = list(combinations(range(h), 2))
        triples = list(combinations(range(h), 3))
        matrix = [[int(u in triple and v in triple) for u, v in pairs]
                  for triple in triples]
        r = rank_rational(matrix)
        assert all(sum(row) == 3 for row in matrix)
        equality.append({"h": h, "pair_variables": len(pairs), "triple_equations": len(triples),
                         "rational_rank": r, "solution_dimension": len(pairs) - r})
    assert [e["solution_dimension"] for e in equality] == [2, 0]
    exceptional = {(0,1):2,(2,3):2,(0,2):1,(1,3):1,(0,3):0,(1,2):0}
    assert all(sum(w for (u,v),w in exceptional.items() if u in t and v in t) == 3
               for t in combinations(range(4),3))

    out = {"status": "passed", "field_prime": prime, "alpha": alpha, "alpha_order": order,
        "exponent_formula": "u*v", "order_requirement": "M>3H^2",
        "predecessor": "v*(u+v), M>6H^2 was correct but its extra square term is unnecessary",
        "rank_cases": rank_cases, "distinct_path_gain_cases": path_cases,
        "integer_triangle_checks": integer_triangles, "integer_four_cycle_checks": integer_four_cycles,
        "H5_undirected_five_cycle_exponents": five_cycle_exponents,
        "integer_zero_graph_cost_bound_cases": cost_bound_cases,
        "profiles": profiles, "full_encoding_witnesses": witnesses,
        "footprint_equality_linear_systems": equality,
        "negative_controls": [
            {"name": "balanced_gains_if_order_condition_removed", "alpha": 1,
             "triangle_indices": triangle_indices, "rank": triangle_rank},
            {"name": "four_independence_does_not_imply_five", "h": 4,
             "column_indices": five_indices, "pairs": [pairs4[i] for i in five_indices], "rank": five_rank},
            {"name": "H4_nonuniform_capacity_footprints", "weights":
             [{"pair": pair, "multiplicity": weight} for pair, weight in exceptional.items()]}],
        "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "independence": "direct modular Gaussian rank; no gain-graph oracle or candidate code imported",
        "protected_search_executed": False, "formal_proof_kernel_claim": False,
        "performance_claim": False}
    args.output.write_text(json.dumps(out, indent=2) + "\n")
    print(json.dumps({"status": "passed", "rank_cases": rank_cases,
        "distinct_path_gain_cases": path_cases, "integer_triangle_checks": integer_triangles,
        "integer_four_cycle_checks": integer_four_cycles,
        "integer_zero_graph_cost_bound_cases": cost_bound_cases}))


if __name__ == "__main__":
    main()
