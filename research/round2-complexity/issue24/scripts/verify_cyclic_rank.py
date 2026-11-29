#!/usr/bin/env python3
"""Exact bounded scalar checks of the polynomial ideal-rank certificate.

Independent of the Rust sparse decoder: construct the linear map from direct
length-2*q convolution and compare its binary row rank with polynomial gcd.
No benchmark, solver, event-history replay or previous experiment is used.
"""

import hashlib
import json
from pathlib import Path


def remainder(a, b):
    while a and a.bit_length() >= b.bit_length():
        a ^= b << (a.bit_length() - b.bit_length())
    return a


def gcd(a, b):
    while b:
        a, b = b, remainder(a, b)
    return a


def direct_cyclic(a, b, length):
    value = 0
    for i in range(length):
        for j in range(length):
            if ((a >> i) & 1) and ((b >> j) & 1):
                value ^= 1 << ((i + j) % length)
    return value


def rank(vectors):
    pivots = {}
    for vector in vectors:
        while vector:
            leading = vector.bit_length() - 1
            if leading not in pivots:
                pivots[leading] = vector
                break
            vector ^= pivots[leading]
    return len(pivots)


def main():
    rank_cases = 0
    dimension_rows = []
    for q in range(1, 8):
        f = (1 << q) | 1
        for sx in range(1 << q):
            for sy in range(1 << q):
                # These are original 2*q-dimensional output changes, not
                # a matrix constructed using the claimed compressed formula.
                columns = []
                for i in range(q):
                    paired = (1 << i) | (1 << (i + q))
                    columns.append(direct_cyclic(paired, sy, 2 * q))
                    columns.append(direct_cyclic(sx, paired, 2 * q))
                expected = q - (gcd(gcd(sx, sy), f).bit_length() - 1)
                observed = rank(columns)
                assert observed == expected, (q, sx, sy, observed, expected)
                rank_cases += 1
        dimension_rows.append({"q": q, "all_fixed_support_value_pairs": 1 << (2 * q)})

    zero_product_checks = 0
    for q in range(1, 17):
        for i in range(q):
            for j in range(q):
                left = (1 << i) | (1 << (i + q))
                right = (1 << j) | (1 << (j + q))
                assert direct_cyclic(left, right, 2 * q) == 0
                zero_product_checks += 1
    assert direct_cyclic(2, 2, 4) == 4  # Retained ordinary-carry counterexample.
    print(json.dumps({
        "status": "pass",
        "field": "GF(2)",
        "rank_cases": rank_cases,
        "zero_product_basis_pairs": zero_product_checks,
        "dimensions": dimension_rows,
        "ordinary_carry_counterexample": {"q": 2, "x_bits": 2, "y_bits": 2, "product_bits": 4},
        "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "scope": "Finite corroboration of self-contained proofs, not a proof by sampling.",
        "hardware_performance_claim": False,
    }, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
