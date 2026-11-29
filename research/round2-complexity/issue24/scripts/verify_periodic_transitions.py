#!/usr/bin/env python3
"""Bounded exact checks for PERIODIC-TRANSITIONS.md, after source publication.

The oracle enumerates read sets and directly tests rowspace containment.
It does not use the normalized-column theorem to decide feasibility.
No previous issue24 checker or historical matrix experiment is imported.
Stdlib only; no elapsed-time or hardware-performance assertions.
"""

from functools import lru_cache
import hashlib
from itertools import product
import json
from math import gcd
from pathlib import Path


def partitions(width):
    """Every set partition exactly once, in restricted-growth order."""
    labels = [0] * width

    def visit(position, maximum):
        if position == width:
            yield tuple(
                tuple(j for j, label in enumerate(labels) if label == block)
                for block in range(maximum + 1)
            )
            return
        for label in range(maximum + 2):
            labels[position] = label
            yield from visit(position + 1, max(maximum, label))

    yield from visit(1, 0)


def echelon(rows, prime, width):
    basis = {}
    for row in rows:
        value = [entry % prime for entry in row]
        assert len(value) == width
        for pivot in sorted(basis):
            multiplier = value[pivot]
            if multiplier:
                value = [
                    (left - multiplier * right) % prime
                    for left, right in zip(value, basis[pivot])
                ]
        pivot = next((i for i, entry in enumerate(value) if entry), None)
        if pivot is not None:
            inverse = pow(value[pivot], -1, prime)
            basis[pivot] = tuple(entry * inverse % prime for entry in value)
    return tuple((pivot, basis[pivot]) for pivot in sorted(basis))


def in_span(row, basis, prime):
    value = list(row)
    for pivot, generator in basis:
        multiplier = value[pivot]
        if multiplier:
            value = [
                (left - multiplier * right) % prime
                for left, right in zip(value, generator)
            ]
    return not any(value)


@lru_cache(maxsize=None)
def read_spaces(source, prime, width):
    units = [tuple(int(i == j) for j in range(width)) for i in range(width)]
    return tuple(
        echelon(
            source + tuple(units[i] for i in range(width) if mask >> i & 1),
            prime,
            width,
        )
        for mask in range(1 << width)
    )


def feasible_reads(source, target, prime, width):
    spaces = read_spaces(source, prime, width)
    valid = tuple(
        mask
        for mask, basis in enumerate(spaces)
        if all(in_span(row, basis, prime) for row in target)
    )
    assert valid
    return valid, len(spaces)


def source_matrix(blocks, coefficients):
    return tuple(
        tuple(coefficients[j] if j in block else 0 for j in range(len(coefficients)))
        for block in blocks
    )


def matvec(matrix, values, prime):
    return tuple(sum(a * b for a, b in zip(row, values)) % prime for row in matrix)


def mask_cost(mask, costs):
    return sum(cost for j, cost in enumerate(costs) if mask >> j & 1)


def normalized_plan(blocks, coefficients, target, costs, prime):
    """The proposed theorem, kept separate from the rowspace oracle."""
    width = len(coefficients)
    read_mask = (1 << width) - 1
    retained = []
    saved = 0
    for block in blocks:
        groups = {}
        for j in block:
            inverse = pow(coefficients[j], -1, prime)
            column = tuple(row[j] * inverse % prime for row in target)
            groups.setdefault(column, []).append(j)
        column, indices = max(
            groups.items(), key=lambda item: sum(costs[j] for j in item[1])
        )
        for j in indices:
            read_mask &= ~(1 << j)
        saved += sum(costs[j] for j in indices)
        retained.append((block, column))
    formula = sum(costs) - saved
    assert mask_cost(read_mask, costs) == formula
    return formula, read_mask, retained


def decode_plan(values, old, coefficients, target, read_mask, retained, prime):
    answer = [0] * len(target)
    for j, value in enumerate(values):
        if read_mask >> j & 1:
            for row, output in enumerate(target):
                answer[row] += output[j] * value
    for old_value, (block, column) in zip(old, retained):
        rest = old_value - sum(
            coefficients[j] * values[j] for j in block if read_mask >> j & 1
        )
        for row, coefficient in enumerate(column):
            answer[row] += coefficient * rest
    return tuple(value % prime for value in answer)


@lru_cache(maxsize=None)
def raw_samples(prime, width):
    if prime == 2:
        return tuple(product(range(2), repeat=width))
    return (
        (0,) * width,
        (1,) * width,
        tuple(j % prime for j in range(width)),
        tuple((2 * j + 1) % prime for j in range(width)),
        (prime - 1,) * width,
    )


def general_case(blocks, coefficients, target, prime, totals):
    width = len(coefficients)
    source = source_matrix(blocks, coefficients)
    valid, decisions = feasible_reads(source, target, prime, width)
    totals["general_matrix_cases"] += 1
    totals["oracle_read_set_decisions"] += decisions
    costs = (
        (1,) * width,
        tuple((j + len(blocks)) % 3 for j in range(width)),
        (0,) * width,
    )
    samples = tuple(
        (values, matvec(source, values, prime), matvec(target, values, prime))
        for values in raw_samples(prime, width)
    )
    for weights in costs:
        formula, read_mask, retained = normalized_plan(
            blocks, coefficients, target, weights, prime
        )
        assert read_mask in valid
        oracle = min(mask_cost(mask, weights) for mask in valid)
        assert formula == oracle
        totals["weighted_partition_cases"] += 1
        for values, old, expected in samples:
            assert decode_plan(
                values, old, coefficients, target, read_mask, retained, prime
            ) == expected
            totals["decoded_raw_states"] += 1


def periodic_case(length, old_period, new_period, active, prime, totals):
    width = active * length
    coefficients = tuple(
        1 if factor == 0 else prime - 1
        for factor in range(active)
        for _ in range(length)
    )
    blocks = tuple(
        tuple(j for j in range(width) if (j % length) % old_period == residue)
        for residue in range(old_period)
    )
    source = source_matrix(blocks, coefficients)
    target = tuple(
        tuple(
            coefficients[j] if (j % length) % new_period == residue else 0
            for j in range(width)
        )
        for residue in range(new_period)
    )
    common = gcd(old_period, new_period)
    expected_tau = active * (length // new_period) * (new_period - common)
    expected_delta = new_period - common if active else 0
    delta = len(echelon(source + target, prime, width)) - len(
        echelon(source, prime, width)
    )
    assert delta == expected_delta
    valid, decisions = feasible_reads(source, target, prime, width)
    assert min(mask.bit_count() for mask in valid) == expected_tau

    # A second, explicit periodic construction: leave new residues [0, common).
    read_mask = sum(
        1 << j
        for j in range(width)
        if (j % length) % new_period >= common
    )
    assert read_mask in valid
    assert read_mask.bit_count() == expected_tau
    samples = raw_samples(prime, width) if active else ((),)
    for values in samples:
        old = matvec(source, values, prime)
        new = [0] * new_period
        for j, value in enumerate(values):
            residue = (j % length) % new_period
            if residue >= common:
                new[residue] += coefficients[j] * value
        for residue in range(common):
            new[residue] = sum(
                old[i] for i in range(old_period) if i % common == residue
            ) - sum(
                new[i]
                for i in range(common, new_period)
                if i % common == residue
            )
        assert tuple(value % prime for value in new) == matvec(target, values, prime)
        totals["decoded_raw_states"] += 1
    totals["periodic_cases"] += 1
    totals["periodic_active_cases" if active else "periodic_inactive_cases"] += 1
    totals["oracle_read_set_decisions"] += decisions


def main():
    totals = {
        "general_matrix_cases": 0,
        "weighted_partition_cases": 0,
        "periodic_cases": 0,
        "periodic_active_cases": 0,
        "periodic_inactive_cases": 0,
        "oracle_read_set_decisions": 0,
        "decoded_raw_states": 0,
    }
    binary_cases = 0
    for width in range(1, 5):
        for blocks in partitions(width):
            for row_bits in product(range(1 << width), repeat=2):
                target = tuple(
                    tuple((bits >> j) & 1 for j in range(width)) for bits in row_bits
                )
                general_case(blocks, (1,) * width, target, 2, totals)
                binary_cases += 1
    assert binary_cases == 4196

    weighted_field_cases = 0
    for prime in (3, 5):
        for width in range(1, 5):
            for blocks in partitions(width):
                for seed in range(8):
                    coefficients = tuple(
                        1 if seed == 0 else 1 + ((seed + j - 1) % (prime - 1))
                        for j in range(width)
                    )
                    target = (
                        tuple(((seed + 1) * (j + 1) + j * j) % prime for j in range(width)),
                        tuple(
                            ((seed // 2 + 1) * (j + 1) ** 2 + seed + 2 * j) % prime
                            for j in range(width)
                        ),
                    )
                    general_case(blocks, coefficients, target, prime, totals)
                    weighted_field_cases += 1
    assert weighted_field_cases == 368

    for prime in (2, 3):
        for length in range(1, 5):
            divisors = [d for d in range(1, length + 1) if length % d == 0]
            for old_period, new_period in product(divisors, repeat=2):
                for active in (0, 1, 2):
                    periodic_case(length, old_period, new_period, active, prime, totals)
        # Non-nested periods, including 2 -> 3. The one-factor dimension is six.
        for old_period, new_period in product((1, 2, 3, 6), repeat=2):
            periodic_case(6, old_period, new_period, 1, prime, totals)

    expected = {
        "general_matrix_cases": 4564,
        "weighted_partition_cases": 13692,
        "periodic_cases": 140,
        "periodic_active_cases": 104,
        "periodic_inactive_cases": 36,
        "oracle_read_set_decisions": 76504,
        "decoded_raw_states": 202070,
    }
    assert totals == expected, (totals, expected)
    print(json.dumps({
        "status": "pass",
        "scope": "new exact partition and periodic transition checks; no timing claim",
        "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "exhaustive_binary_partition_matrices": binary_cases,
        "deterministic_weighted_field_matrices": weighted_field_cases,
        "maximum_source_coordinates": 8,
        "maximum_read_sets_per_case": 256,
        "oracle": "direct rowspace containment after adjoining every candidate read set",
        "counts": totals,
        "all_assertions_passed": True,
    }, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
