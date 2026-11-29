#!/usr/bin/env python3
"""Independent finite-model review oracle; no timing or benchmark operations.

The reference calculations use direct Lagrange values and product values, not
the target's incremental coefficient interpolation or inverse-bin histogram.
The target program is executed only after reference results are calculated.
"""

import itertools as it
import json
import math
import pathlib
import subprocess
import sys
from collections import Counter


ROOT = pathlib.Path('/workspace/scratch/277547d165cf')
TARGET = ROOT / 'nazo-state/research/number-theory-algebra/finite_models.py'


def polynomial_value_table(xs, ys, modulus):
    """Lagrange basis evaluated directly at each field element."""
    if len(xs) != len(set(xs)) or len(xs) != len(ys):
        raise AssertionError('invalid interpolation constraints')
    q_values = []
    p_values = []
    denominator_inverses = []
    for i, xi in enumerate(xs):
        denominator = math.prod(xi - xj for j, xj in enumerate(xs) if j != i)
        denominator_inverses.append(pow(denominator % modulus, -1, modulus))
    for x in range(modulus):
        p_values.append(math.prod(x - xi for xi in xs) % modulus)
        value = 0
        for i, yi in enumerate(ys):
            numerator = math.prod(x - xj for j, xj in enumerate(xs) if j != i)
            value += yi * numerator * denominator_inverses[i]
        q_values.append(value % modulus)
    return p_values, q_values


def direct_selector(xs, ys, modulus):
    p_values, q_values = polynomial_value_table(xs, ys, modulus)
    roots = frozenset(xs)
    allowed = frozenset(ys)
    if len(allowed) != len(ys):
        raise AssertionError('labels must be distinct')
    absent = tuple(set(range(modulus)) - roots)
    # Deliberately enumerate all c and all x, with no inverse-to-c histogram.
    errors = [sum((q_values[x] + c * p_values[x]) % modulus in allowed
                  for x in absent) for c in range(modulus)]
    for c in range(modulus):
        assert all((q_values[x] + c * p_values[x]) % modulus == y
                   for x, y in zip(xs, ys, strict=True))
    assert sum(errors) == (modulus - len(xs)) * len(allowed)
    minimum = min(errors)
    assert minimum <= ((modulus - len(xs)) * len(allowed)) // modulus
    return errors.index(minimum), errors, minimum


def reference_residual():
    config_count = 0
    f7_minima = Counter()
    for size in (1, 2, 3, 4):
        for roots in it.combinations(range(7), size):
            for labels in it.permutations(range(1, size + 1)):
                _, _, minimum = direct_selector(roots, labels, 7)
                f7_minima[(size, minimum)] += 1
                config_count += 1
    assert config_count == sum(math.comb(7, m) * math.factorial(m) for m in range(1, 5))
    examples = []
    for size in range(1, 9):
        for seed in range(16):
            roots = tuple((19 * seed + 37 * i) % 251 for i in range(size))
            labels = tuple(1 + (i + seed % size) % size for i in range(size))
            selected, errors, minimum = direct_selector(roots, labels, 251)
            examples.append(dict(size=size, seed=seed, selected_scale=selected,
                                 original_false_preimages=errors[0],
                                 selected_false_preimages=minimum,
                                 guaranteed_upper_bound=size - 1))
    return dict(exhaustive_field7_configurations=config_count,
                field251_configurations=len(examples), field251_results=examples), f7_minima


def enumerate_assignments(allowed):
    """Backtracking with distinct occupied slots, instead of permutation filtering."""
    out = []
    def extend(partial, occupied):
        key = len(partial)
        if key == len(allowed):
            out.append(tuple(partial))
            return
        for slot in sorted(allowed[key] - occupied):
            extend(partial + [slot], occupied | {slot})
    extend([], set())
    return out


def connected_by_legal_swaps(allowed, placements):
    if not placements:
        return True
    remaining = {placements[0]}
    visited = set()
    while remaining:
        state = remaining.pop()
        visited.add(state)
        for first in range(len(state)):
            for second in range(first + 1, len(state)):
                if state[second] not in allowed[first] or state[first] not in allowed[second]:
                    continue
                updated = list(state)
                updated[first], updated[second] = updated[second], updated[first]
                updated = tuple(updated)
                if updated not in visited:
                    remaining.add(updated)
    return len(visited) == len(placements)


def reference_placement():
    feasible = 0
    disconnected = []
    matching_distribution = Counter()
    for integer in range(512):
        allowed = [{j for j in range(3) if (integer >> (3 * i + j)) & 1}
                   for i in range(3)]
        states = enumerate_assignments(allowed)
        matching_distribution[len(states)] += 1
        if not states:
            continue
        feasible += 1
        if not connected_by_legal_swaps(allowed, states):
            disconnected.append(dict(edge_mask=integer, edges=sum(map(len, allowed)),
                                     matchings=states))
    smallest = min(x['edges'] for x in disconnected)
    cycles = []
    for size in range(3, 11):
        allowed = [{i, (i + 1) % size} for i in range(size)]
        states = enumerate_assignments(allowed)
        assert len(states) == 2
        # Verify independently that no legal transition changes a proper subset.
        assert states[0] == tuple(range(size))
        assert states[1] == tuple((i + 1) % size for i in range(size))
        assert not connected_by_legal_swaps(allowed, states)
        difference = sum(x != y for x, y in zip(states[0], states[1], strict=True))
        cycles.append(dict(keys=size, feasible_matchings=2,
                           required_simultaneous_movement=difference))
    result = dict(all_three_by_three_graphs=512, graphs_with_perfect_matching=feasible,
                  disconnected_under_two_key_swaps=len(disconnected), minimal_edges=smallest,
                  minimal_witness=next(x for x in disconnected if x['edges'] == smallest),
                  chordless_cycles=cycles)
    return result, matching_distribution, [x['edge_mask'] for x in disconnected]


def reference_sphere():
    # Enumerate integers first and decode their digits, unlike the target's
    # vector-to-integer generation.
    norms = {}
    for integer in range(8 ** 3):
        digits = [(integer // 8 ** j) % 8 for j in range(3)]
        if all(d < 4 for d in digits):
            norm = sum(d * d for d in digits)
            norms.setdefault(norm, []).append(integer)
    radius = min(norms, key=lambda r: (-len(norms[r]), r))
    codes = norms[radius]
    for left, right in it.combinations(codes, 2):
        assert left + right != 2 * left and left + right != 2 * right
        assert all(left + right != 2 * middle for middle in codes)
    sample = [0, 4, 9]
    assert all(2 * center != left + right
               for center in sample for left, right in it.combinations(sample, 2)
               if center != left and center != right)
    assert sample[0] % 4 == sample[1] % 4
    return dict(digit_bound=4, dimensions=3, base=8, norm=radius,
                count=len(codes), universe=512, codes=codes,
                progression_free_cache_collision=sample, cache_modulus=4), norms


def sparse_equations_solution(size):
    # Solve the linear equations independently by forward Gaussian elimination
    # over bit-packed GF(2) rows, not the target's backwards XOR recurrence.
    # A row is a coefficient bitset plus the right-hand-side bit at position n.
    rows = [(1 << i) | ((1 << (i + 1)) if i + 1 < size else (1 << size))
            for i in range(size)]
    for col in reversed(range(size)):
        pivot = next(i for i in range(col, -1, -1) if (rows[i] >> col) & 1)
        rows[col], rows[pivot] = rows[pivot], rows[col]
        for i in range(col):
            if (rows[i] >> col) & 1:
                rows[i] ^= rows[col]
    solution = [(row >> size) & 1 for row in rows]
    assert all(solution)
    assert all(solution[i] ^ solution[i + 1] == 0 for i in range(size - 1))
    assert solution[-1] == 1
    return dict(size=size, row_support_max=min(2, size), changed_coordinates=sum(solution))


def main():
    placement, distribution, disconnected_masks = reference_placement()
    residual, f7_minima = reference_residual()
    sphere, norm_classes = reference_sphere()
    a, b = (0, 4, 5), (1, 2, 6)
    sa = (len(a), sum(a), sum(pow(x, 2) for x in a))
    sb = (len(b), sum(b), sum(pow(x, 2) for x in b))
    assert sa == sb == (3, 9, 41)
    assert set(a) != set(b)
    field_a, field_b = (1, 13, 15), (2, 3, 7)
    assert sum(field_a) % 17 == sum(field_b) % 17 == 12
    assert math.prod(field_a) % 17 == math.prod(field_b) % 17 == 8
    assert (5 - 1) * (5 - 3) % 8 == 0
    assert 5 not in {1, 3}
    independent = dict(
        schema=1, evidence_kind='exact finite checks, not timing or formal-kernel verification',
        moment_collision=dict(a=list(a), b=list(b), summary=[3, 9, 41]),
        sum_product_collision_field17=dict(a=list(field_a), b=list(field_b), count=3, sum=12, product=8),
        ring8_false_root=dict(keys=[1, 3], query=5, evaluated_product=0),
        sparse_inverse=[sparse_equations_solution(size) for size in (1, 2, 3, 8, 64, 1024)],
        sphere=sphere, placement=placement, residual=residual)
    # JSON normalization converts the independently enumerated tuples to lists.
    independent = json.loads(json.dumps(independent))
    # Only now execute target and inspect its stored output.
    fresh_target = json.loads(subprocess.run([sys.executable, str(TARGET)], check=True,
                                             text=True, capture_output=True).stdout)
    stored_target = json.loads((TARGET.parent / 'results/finite-models.json').read_text())
    assert independent == fresh_target, 'independent reference disagrees with fresh target'
    assert independent == stored_target, 'stored target differs from independent reference'
    # Additional scope checks: m=1 and m=2 have zero-optimum examples in every
    # field251 fixture; deliberately no random-workload inference follows.
    assert all(x['selected_false_preimages'] == 0 for x in residual['field251_results'] if x['size'] <= 2)
    report = dict(
        status='all independently reconstructed outputs equal fresh and stored target output',
        independent_methods=dict(
            polynomial='direct Lagrange point values and product values; enumerate all c and x',
            matching='recursive injective assignments; explicit legality of each swapped pair',
            sphere='decode integer addresses to digits; independently group by squared norm',
            sparse='bit-packed Gaussian elimination over GF(2)'),
        graph_matching_count_distribution={str(k): v for k, v in sorted(distribution.items())},
        disconnected_masks=disconnected_masks,
        sphere_maximum_class_size=max(map(len, norm_classes.values())),
        sphere_tied_maximum_norms=sorted(k for k, v in norm_classes.items() if len(v) == len(sphere['codes'])),
        f7_minimum_distribution=[dict(size=size, minimum=minimum, count=count)
                                 for (size, minimum), count in sorted(f7_minima.items())],
        verified_output=independent)
    output = ROOT / 'finite_review_results.json'
    output.write_text(json.dumps(report, indent=2, sort_keys=True) + '\n')
    print(json.dumps({k: v for k, v in report.items() if k != 'verified_output'}, indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
