#!/usr/bin/env python3
"""Bounded exact checks, not a benchmark and not an online planner.

Frozen domains are described in ../theory-block-observability.md. No third-party
modules, historical-result regeneration, random search, or timing conclusions.
"""

from functools import lru_cache
from itertools import product
import hashlib
import json
from pathlib import Path


def rank(rows):
    basis = {}
    for row in rows:
        while row:
            lead = row.bit_length() - 1
            if lead not in basis:
                basis[lead] = row
                break
            row ^= basis[lead]
    return len(basis)


def feasible(rows, targets):
    return rank(rows) == rank([*rows, *targets])


def observation(row, state):
    return (row & state).bit_count() & 1


def truth_decodable(rows, targets, bits):
    answers = {}
    for state in range(1 << bits):
        seen = tuple(observation(row, state) for row in rows)
        answer = tuple(observation(row, state) for row in targets)
        if seen in answers and answers[seen] != answer:
            return False
        answers[seen] = answer
    return True


def partitions(n):
    """All unlabelled set partitions, once each; entries are block IDs."""
    if n == 0:
        yield ()
        return
    def extend(prefix, highest):
        if len(prefix) == n:
            yield tuple(prefix)
            return
        for label in range(highest + 2):
            prefix.append(label)
            yield from extend(prefix, max(highest, label))
            prefix.pop()
    yield from extend([0], 0)


def blocks_from_partition(rows, partition):
    return [[row for row, label in zip(rows, partition) if label == j]
            for j in range(max(partition) + 1)]


def block_oracle(blocks, targets, old_rows=(), weights=None):
    """Exponential diagnostic oracle returning a complete feasible support.

    Selection depends on the fixed schema, never on the unknown raw values.
    Planning and construction are deliberately not claimed to be free.
    """
    if weights is None:
        weights = [1] * len(blocks)
    best = None
    for mask in range(1 << len(blocks)):
        selected = [i for i in range(len(blocks)) if mask & (1 << i)]
        rows = [*old_rows, *(row for i in selected for row in blocks[i])]
        if feasible(rows, targets):
            candidate = (sum(weights[i] for i in selected), selected)
            if best is None or candidate < best:
                best = candidate
    return best


def adaptive_oracle(blocks, target, bits):
    """Independent full decision tree over all raw states; no rank premise."""
    @lru_cache(None)
    def visit(states, unused):
        if len({observation(target, state) for state in states}) <= 1:
            return 0
        best = float("inf")
        for j, block in enumerate(blocks):
            if not (unused & (1 << j)):
                continue
            branches = {}
            for state in states:
                key = tuple(observation(row, state) for row in block)
                branches.setdefault(key, []).append(state)
            if len(branches) == 1:
                continue
            cost = 1 + max(visit(tuple(branch), unused ^ (1 << j))
                           for branch in branches.values())
            best = min(best, cost)
        return best
    return visit(tuple(range(1 << bits)), (1 << len(blocks)) - 1)


def check_block_reads():
    # h0=x0+x1+x2, h1=x0+x3, then available raws x1,x2,x3.
    signals = [0b0111, 0b1001, 0b0010, 0b0100, 0b1000]
    old_sets = [[], [0b0011], [0b0101, 0b1010]]
    targets = [(v,) for v in range(1, 16)] + [(1, 2), (1, 8), (3, 12)]
    decisions = 0
    adaptive = 0
    partition_count = 0
    for partition in partitions(len(signals)):
        partition_count += 1
        blocks = blocks_from_partition(signals, partition)
        for old in old_sets:
            for mask in range(1 << len(blocks)):
                rows = [*old, *(row for j, block in enumerate(blocks)
                                if mask & (1 << j) for row in block)]
                for target in targets:
                    assert feasible(rows, target) == truth_decodable(rows, target, 4)
                    decisions += 1
        optimum = block_oracle(blocks, [1])
        assert optimum is not None
        assert adaptive_oracle(blocks, 1, 4) == optimum[0]
        adaptive += 1
    reversal_blocks = [[signals[0], signals[2], signals[3]], [signals[1]], [signals[4]]]
    cell_optimum = block_oracle([[row] for row in signals], [1])
    line_optimum = block_oracle(reversal_blocks, [1])
    assert cell_optimum == (2, [1, 4])
    assert line_optimum == (1, [0])
    return {"raw_bits": 4, "access_signals": signals,
            "all_partitions": partition_count, "span_vs_truth_decisions": decisions,
            "complete_adaptive_tree_comparisons": adaptive,
            "strict_reversal": {"cell_optimum": cell_optimum,
                                "block_optimum": line_optimum,
                                "block_signals": reversal_blocks}}


def transformed(direction, rows):
    return sum(observation(row, direction) << i for i, row in enumerate(rows))


def canonical_transform_exists(directions, capacities, bits):
    ranges = []
    start = 0
    for capacity in capacities:
        ranges.append(((1 << capacity) - 1) << start)
        start += capacity
    assert start == bits
    checked = 0
    first = None
    for rows in product(range(1, 1 << bits), repeat=bits):
        if rank(rows) != bits:
            continue
        checked += 1
        if all(sum(bool(transformed(v, rows) & mask) for mask in ranges) <= 1
               for v in directions):
            if first is None:
                first = list(rows)
    return first, checked


def direct_sum_cover_exists(directions, capacities, bits):
    for labels in product(range(len(capacities)), repeat=len(directions)):
        spans = [[v for v, label in zip(directions, labels) if label == j]
                 for j in range(len(capacities))]
        dimensions = [rank(rows) for rows in spans]
        if (all(dim <= cap for dim, cap in zip(dimensions, capacities))
                and sum(dimensions) == rank(directions) == bits):
            return True
    return False


def check_canonical_blocks():
    cases = [(2, [1, 2], [1, 1]), (2, [1, 2, 3], [1, 1]),
             (3, [1, 2, 3, 4], [2, 1]), (3, list(range(1, 8)), [2, 1])]
    results = []
    for bits, directions, capacities in cases:
        witness, checked = canonical_transform_exists(directions, capacities, bits)
        direct = direct_sum_cover_exists(directions, capacities, bits)
        assert (witness is not None) == direct
        results.append({"dimension": bits, "directions": directions,
                        "block_capacities": capacities,
                        "invertible_transforms_checked": checked,
                        "possible": direct, "transform_witness": witness})
    # The 3/4 fold directions are the edge columns of K_(3,4), last row removed.
    directions = [(1 << left) ^ ((1 << (3 + right)) if right < 3 else 0)
                  for left in range(3) for right in range(4)]
    assert rank(directions) == 6
    # Every edge pair lies in a four-cycle, checked directly, independent of rank.
    edges = [(u, v) for u in range(3) for v in range(4)]
    cycles = [{(u, v), (u, w), (s, v), (s, w)}
              for u in range(3) for s in range(u + 1, 3)
              for v in range(4) for w in range(v + 1, 4)]
    pairs = 0
    for i, edge in enumerate(edges):
        for other in edges[i + 1:]:
            assert any(edge in cycle and other in cycle for cycle in cycles)
            pairs += 1
    return {"complete_small_transform_cases": results,
            "k3_4": {"rank": 6, "four_cycles": len(cycles),
                      "edge_pairs_with_common_circuit": pairs,
                      "one_block_requires_capacity_at_least": 6}}


def check_seal_line_formula():
    cases = 0
    epsilon_checks = 0
    for n in range(1, 5):
        for partition in partitions(n + 1):
            line_count = max(partition) + 1
            weights = [1 + j % 3 for j in range(line_count)]
            seal_line = partition[n]
            for p in range(1, 1 << n):
                for q in product(range(4), repeat=n):
                    if not any(q):
                        continue  # Logical no-op is outside nonzero-seal grammar.
                    fixed = sum(q[i] != 0 and not (p & (1 << i)) for i in range(n))
                    base_stores = 1 + fixed + p.bit_count()
                    possible = {seal_line}
                    saving = [0, 0, 0, 0]
                    for line in range(line_count):
                        members = [i for i in range(n) if partition[i] == line]
                        variable = [q[i] for i in members if p & (1 << i)]
                        forced = line == seal_line or any(
                            q[i] != 0 and not (p & (1 << i)) for i in members)
                        if forced or variable:
                            possible.add(line)
                        if not forced and variable and len(set(variable)) == 1:
                            saving[variable[0]] += weights[line]
                    constant_lines = sum(weights[line] for line in possible)
                    predicted = []
                    observed = []
                    for epsilon in (1, 2, 3):
                        writes = [i for i in range(n)
                                  if q[i] ^ (epsilon if p & (1 << i) else 0)] + [n]
                        lines = {partition[i] for i in writes}
                        direct = 2 * len(writes) + sum(weights[line] for line in lines)
                        frequency = sum(p & (1 << i) != 0 and q[i] == epsilon
                                        for i in range(n))
                        formula = 2 * (base_stores - frequency) + constant_lines - saving[epsilon]
                        assert direct == formula
                        predicted.append(formula)
                        observed.append(direct)
                        epsilon_checks += 1
                    assert min(predicted) == min(observed)
                    cases += 1
    return {"max_tree_cells": 4, "alphabet": "two-bit XOR words",
            "nonzero_epsilon_values": [1, 2, 3],
            "partitions_include_final_seal": True,
            "store_weight": 2, "line_weights": "1+(line_id mod 3)",
            "parameter_cases": cases, "direct_formula_comparisons": epsilon_checks,
            "scope": "affine support formula only; not publication correctness or traffic"}


def main():
    result = {
        "kind": "bounded_exact_mathematical_check",
        "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "block_observability": check_block_reads(),
        "canonical_one_block": check_canonical_blocks(),
        "independent_seal_support_check": check_seal_line_formula(),
        "hardware_measurement": False,
        "online_algorithm_claim": False,
    }
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
