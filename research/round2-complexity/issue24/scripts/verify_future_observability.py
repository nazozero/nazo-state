#!/usr/bin/env python3
"""Bounded exact checks for FUTURE-OBSERVABILITY.md; never a benchmark.

Freeze and publish this source before execution. No files are modified.
The finite cases are independent checks, not substitutes for the proofs.
"""

from hashlib import sha256
from itertools import product
import json
from pathlib import Path


def vectors(p, n):
    return tuple(product(range(p), repeat=n))


def add(x, y, p):
    return tuple((a + b) % p for a, b in zip(x, y, strict=True))


def dot(x, y, p):
    return sum(a * b for a, b in zip(x, y, strict=True)) % p


def bilinear(matrix, x, y, p):
    # Direct evaluation does not use the quotient update formula.
    return sum(
        x[i] * matrix[i][j] * y[j]
        for i in range(len(x))
        for j in range(len(y))
    ) % p


def basis(rows, n, p):
    result = {}
    for row in rows:
        v = list(row)
        for i in sorted(result):
            if v[i]:
                coefficient = v[i]
                v = [(a - coefficient * b) % p for a, b in zip(v, result[i])]
        pivot = next((i for i in range(n) if v[i]), None)
        if pivot is None:
            continue
        inverse = pow(v[pivot], -1, p)
        v = [(a * inverse) % p for a in v]
        for i, old in tuple(result.items()):
            if old[pivot]:
                coefficient = old[pivot]
                result[i] = tuple(
                    (a - coefficient * b) % p for a, b in zip(old, v)
                )
        result[pivot] = tuple(v)
    return tuple(result[i] for i in sorted(result))


def span(generators, n, p):
    return tuple(
        tuple(
            sum(coefficient * row[i] for coefficient, row in zip(coefficients, generators)) % p
            for i in range(n)
        )
        for coefficients in vectors(p, len(generators))
    )


def signature(forms, u_basis, v_basis, x, y, p):
    return (
        tuple(bilinear(a, x, y, p) for a in forms),
        tuple(bilinear(a, u, y, p) for a in forms for u in u_basis),
        tuple(bilinear(a, x, v, p) for a in forms for v in v_basis),
    )


F2_SUBSPACES_2 = (
    (),
    ((1, 0),),
    ((0, 1),),
    ((1, 1),),
    ((1, 0), (0, 1)),
)
F2_MATRICES_2 = tuple((row[:2], row[2:]) for row in vectors(2, 4))


def check_bilinear_signatures():
    states = tuple(product(vectors(2, 2), repeat=2))
    configs = state_cases = transitions = compatible_configs = invariant_checks = 0
    for forms in product(F2_MATRICES_2, repeat=2):
        for u_basis, v_basis in product(F2_SUBSPACES_2, repeat=2):
            compatible = all(
                bilinear(a, u, v, 2) == 0
                for a in forms for u in u_basis for v in v_basis
            )
            configs += 1
            compatible_configs += int(compatible)
            updates = tuple(product(span(u_basis, 2, 2), span(v_basis, 2, 2)))
            signature_to_behavior = {}
            behavior_to_signature = {}
            for x, y in states:
                state_cases += 1
                old = signature(forms, u_basis, v_basis, x, y, 2)
                behavior = []
                for u, v in updates:
                    transitions += 1
                    x_new, y_new = add(x, u, 2), add(y, v, 2)
                    actual = tuple(bilinear(a, x_new, y_new, 2) for a in forms)
                    predicted = tuple(
                        (bilinear(a, x, y, 2) + bilinear(a, u, y, 2)
                         + bilinear(a, x, v, 2) + bilinear(a, u, v, 2)) % 2
                        for a in forms
                    )
                    assert actual == predicted
                    behavior.extend(actual)
                    if compatible:
                        new = signature(forms, u_basis, v_basis, x_new, y_new, 2)
                        assert old[1:] == new[1:]
                        invariant_checks += 1
                behavior = tuple(behavior)
                if old in signature_to_behavior:
                    assert signature_to_behavior[old] == behavior
                signature_to_behavior[old] = behavior
                if behavior in behavior_to_signature:
                    assert behavior_to_signature[behavior] == old
                behavior_to_signature[behavior] = old
    assert configs == 6400 and state_cases == 102400 and transitions == 495616
    return {
        "field": 2,
        "forms_per_configuration": 2,
        "matrix_shape": [2, 2],
        "all_configurations": configs,
        "all_initial_states_across_configurations": state_cases,
        "one_step_transitions": transitions,
        "compatible_configurations": compatible_configs,
        "persistent_derivative_checks": invariant_checks,
        "signature_and_future_behavior_partitions_agree": True,
    }


def count_formula(matrix, u_basis, v_basis, n, m, p):
    k = len(basis(matrix, m, p))
    a = len(basis(
        (tuple(sum(u[i] * matrix[i][j] for i in range(n)) % p for j in range(m))
         for u in u_basis), m, p))
    b = len(basis(
        (tuple(sum(matrix[i][j] * v[j] for j in range(m)) % p for i in range(n))
         for v in v_basis), n, p))
    assert a + b <= k
    expected = p ** (a + b + 1) if a + b < k else p ** (k + 1) - p + 1
    actual = len({
        signature((matrix,), u_basis, v_basis, x, y, p)
        for x in vectors(p, n) for y in vectors(p, m)
    })
    assert actual == expected, (matrix, u_basis, v_basis, actual, expected)
    return k, a, b, actual


def check_counts():
    cases = 0
    classes_total = 0
    for matrix in F2_MATRICES_2:
        for u_basis, v_basis in product(F2_SUBSPACES_2, repeat=2):
            if not all(bilinear(matrix, u, v, 2) == 0 for u in u_basis for v in v_basis):
                continue
            _, _, _, count = count_formula(matrix, u_basis, v_basis, 2, 2, 2)
            cases += 1
            classes_total += count
    ternary_cases = []
    identity = tuple(tuple(int(i == j) for j in range(3)) for i in range(3))
    for a in range(4):
        for b in range(4 - a):
            u_basis = identity[:a]
            v_basis = identity[a:a + b]
            _, _, _, count = count_formula(identity, u_basis, v_basis, 3, 3, 3)
            # Independently verify every allowed update against the compressed formula.
            transitions = 0
            for x in vectors(3, 3):
                for y in vectors(3, 3):
                    old_h = bilinear(identity, x, y, 3)
                    alpha, beta = y[:a], x[a:a + b]
                    for u_coefficients in vectors(3, a):
                        for v_coefficients in vectors(3, b):
                            u = u_coefficients + (0,) * (3 - a)
                            v = (0,) * a + v_coefficients + (0,) * (3 - a - b)
                            predicted = (old_h + dot(u_coefficients, alpha, 3)
                                         + dot(beta, v_coefficients, 3)) % 3
                            assert bilinear(identity, add(x, u, 3), add(y, v, 3), 3) == predicted
                            transitions += 1
            ternary_cases.append({"a": a, "b": b, "classes": count, "transitions": transitions})
    assert len(ternary_cases) == 10
    assert sum(row["transitions"] for row in ternary_cases) == 103518
    return {"binary_compatible_cases": cases, "binary_classes_sum": classes_total,
            "ternary_rank_three_cases": ternary_cases}


def row_times_matrix(row, matrix, n_out, p):
    return tuple(sum(row[i] * matrix[i][j] for i in range(len(row))) % p
                 for j in range(n_out))


def future_closure(dimensions, observations, edges, p):
    spaces = [basis(rows, n, p) for rows, n in zip(observations, dimensions, strict=True)]
    rounds = 0
    while True:
        enlarged = []
        for source, n in enumerate(dimensions):
            rows = list(spaces[source])
            for i, target, matrix in edges:
                if i == source:
                    rows.extend(row_times_matrix(row, matrix, n, p) for row in spaces[target])
            enlarged.append(basis(rows, n, p))
        if enlarged == spaces:
            return spaces, rounds
        assert sum(map(len, enlarged)) > sum(map(len, spaces))
        rounds += 1
        assert rounds <= sum(dimensions)
        spaces = enlarged


def check_modes():
    results = []
    for n in range(1, 10):
        rotation = tuple(tuple(int(j == (i + 1) % n) for j in range(n)) for i in range(n))
        rows = ((1,) + (0,) * (n - 1),)
        spaces, rounds = future_closure((n,), (rows,), ((0, 0, rotation),), 2)
        assert len(spaces[0]) == n
        identity = tuple(tuple(int(i == j) for j in range(n)) for i in range(n))
        zero = tuple((0,) * n for _ in range(n))
        reset_spaces, _ = future_closure((n, n), ((), identity), ((0, 1, zero),), 2)
        assert len(reset_spaces[0]) == 0 and len(reset_spaces[1]) == n
        results.append({"n": n, "rotation_future_rank": len(spaces[0]),
                        "rotation_growth_rounds": rounds, "reset_old_rank": 0,
                        "reset_new_rank": n})
    return results


def gf2_degree(polynomial):
    return polynomial.bit_length() - 1


def gf2_remainder(value, divisor):
    while value and gf2_degree(value) >= gf2_degree(divisor):
        value ^= divisor << (gf2_degree(value) - gf2_degree(divisor))
    return value


def gf2_gcd(x, y):
    while y:
        x, y = y, gf2_remainder(x, y)
    return x


def check_ideal_dimension():
    results = []
    for length in range(1, 7):
        modulus = (1 << length) | 1
        mask = (1 << length) - 1
        cases = 0
        for sx in range(1 << length):
            for sy in range(1 << length):
                columns = []
                for factor in (sx, sy):
                    for shift in range(length):
                        rotated = ((factor << shift) | (factor >> (length - shift))) & mask
                        columns.append(tuple((rotated >> j) & 1 for j in range(length)))
                actual = len(basis(columns, length, 2))
                divisor = gf2_gcd(gf2_gcd(sx, sy), modulus)
                expected = length - gf2_degree(divisor)
                assert actual == expected
                cases += 1
        results.append({"length": length, "all_residue_pairs": cases})
    assert sum(row["all_residue_pairs"] for row in results) == 5460
    return results


def main():
    result = {
        "status": "pass",
        "kind": "bounded_exact_arithmetic_checks_not_a_benchmark",
        "parent_checkpoint": "2b4febf6b64767eca4e4682d3c9323e07433247f",
        "source_sha256": sha256(Path(__file__).read_bytes()).hexdigest(),
        "bilinear_signatures": check_bilinear_signatures(),
        "future_class_counts": check_counts(),
        "mode_closures": check_modes(),
        "ideal_dimensions": check_ideal_dimension(),
        "all_checks_passed": True,
    }
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
