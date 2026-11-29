#!/usr/bin/env python3
"""Bounded exact GF(2) checks; no timings or historical experiments.

Enumerate every ambient row subspace through n=4. Compare joint quotient
planning against direct indistinguishability on all raw vectors, scalar
planning against coset enumeration, and membership probes against direct
decision tables. This is finite corroboration, not a proof of arbitrary n.
"""

from collections import deque
import hashlib
import json
from pathlib import Path


def canonical(rows):
    pivots = {}
    for row in rows:
        while row:
            pivot = row.bit_length() - 1
            if pivot in pivots:
                row ^= pivots[pivot]
            else:
                pivots[pivot] = row
                break
    for pivot in sorted(pivots):
        for larger in sorted(pivots):
            if larger > pivot and ((pivots[larger] >> pivot) & 1):
                pivots[larger] ^= pivots[pivot]
    return tuple(pivots[p] for p in sorted(pivots, reverse=True))


def remainder(row, basis):
    for value in basis:
        if (row >> (value.bit_length() - 1)) & 1:
            row ^= value
    return row


def subspaces(n):
    known = {()}
    queue = deque([()])
    while queue:
        basis = queue.popleft()
        for row in range(1, 1 << n):
            extension = canonical((*basis, row))
            if extension not in known:
                known.add(extension)
                queue.append(extension)
    return sorted(known, key=lambda basis: (len(basis), basis))


def quotient_distances(old, n):
    generators = [remainder(1 << i, old) for i in range(n)]
    distances = {(): 0}
    queue = deque([()])
    while queue:
        basis = queue.popleft()
        for generator in generators:
            extension = canonical((*basis, generator))
            if extension not in distances:
                distances[extension] = distances[basis] + 1
                queue.append(extension)
    return distances


def planned_joint_cost(old, desired, distances):
    target = canonical(remainder(row, old) for row in desired)
    return min(
        cost
        for basis, cost in distances.items()
        if all(remainder(row, basis) == 0 for row in target)
    )


def parity(row, vector):
    return (row & vector).bit_count() % 2


def kernel(basis, n):
    return [x for x in range(1 << n) if not any(parity(row, x) for row in basis)]


def direct_joint_cost(old_kernel, desired, n):
    # For each probe mask, compare every pair of inputs differing by a
    # vector invisible to the old summary and the selected raw probes.
    best = n
    for mask in range(1 << n):
        if mask.bit_count() >= best:
            continue
        invisible = (v for v in old_kernel if (v & mask) == 0)
        if all(not any(parity(row, v) for row in desired) for v in invisible):
            best = mask.bit_count()
    return best


def all_codewords(basis):
    words = {0}
    for row in basis:
        words |= {word ^ row for word in list(words)}
    return words


def membership_cost(words, n):
    best = n
    for mask in range(1 << n):
        if mask.bit_count() >= best:
            continue
        observed = {}
        consistent = True
        for vector in range(1 << n):
            observation, answer = vector & mask, vector in words
            if observation in observed and observed[observation] != answer:
                consistent = False
                break
            observed[observation] = answer
        if consistent:
            best = mask.bit_count()
    return best


def main():
    totals = {"joint_cases": 0, "scalar_cases": 0, "membership_cases": 0}
    dimensions = []
    for n in range(1, 5):
        spaces = subspaces(n)
        for old in spaces:
            distances = quotient_distances(old, n)
            old_kernel = kernel(old, n)
            words = all_codewords(old)
            for desired in spaces:
                planned = planned_joint_cost(old, desired, distances)
                direct = direct_joint_cost(old_kernel, desired, n)
                assert planned == direct, (n, old, desired, planned, direct)
                deficit = len(canonical((*old, *desired))) - len(old)
                assert deficit <= planned <= n - len(old)
                totals["joint_cases"] += 1
            for row in range(1 << n):
                scalar = min((row ^ word).bit_count() for word in words)
                planned = planned_joint_cost(old, (row,), distances)
                assert scalar == planned, (n, old, row, scalar, planned)
                totals["scalar_cases"] += 1
            predicted = sum((1 << i) not in words for i in range(n))
            observed = membership_cost(words, n)
            assert predicted == observed, (n, old, predicted, observed)
            totals["membership_cases"] += 1
        dimensions.append({"n": n, "all_subspaces": len(spaces)})
    result = {
        "status": "pass",
        "field": "GF(2)",
        "scope": "all row spaces and raw vectors for each n=1,2,3,4",
        "dimensions": dimensions,
        **totals,
        "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "hardware_performance_claim": False,
    }
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
