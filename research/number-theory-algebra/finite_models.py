#!/usr/bin/env python3
"""Exact, deterministic finite checks. No wall-clock performance claims.

Run: python3 finite_models.py > results/finite-models.json
These checks supplement the scoped proofs, not a proof of the whole engine.
"""

import itertools
import json
from collections import defaultdict


def evaluate(poly, x, p):
    out = 0
    for coefficient in reversed(poly):
        out = (out * x + coefficient) % p
    return out


def interpolate(roots, labels, p):
    characteristic = [1]
    locator = []
    for root, label in zip(roots, labels, strict=True):
        denominator = evaluate(characteristic, root, p)
        assert denominator != 0
        scale = (label - evaluate(locator, root, p)) * pow(denominator, -1, p) % p
        locator += [0] * (len(characteristic) - len(locator))
        locator = [(a + scale * b) % p for a, b in zip(locator, characteristic, strict=True)]
        grown = [0] * (len(characteristic) + 1)
        for i, coefficient in enumerate(characteristic):
            grown[i] = (grown[i] - root * coefficient) % p
            grown[i + 1] = (grown[i + 1] + coefficient) % p
        characteristic = grown
    return characteristic, locator


def select_residual(roots, labels, p):
    characteristic, locator = interpolate(roots, labels, p)
    hist = [0] * p
    allowed = set(labels)
    roots_set = set(roots)
    for x in range(p):
        if x in roots_set:
            continue
        inverse = pow(evaluate(characteristic, x, p), -1, p)
        old = evaluate(locator, x, p)
        for label in allowed:
            hist[(label - old) * inverse % p] += 1
    assert sum(hist) == (p - len(roots)) * len(allowed)
    selected = min(range(p), key=hist.__getitem__)
    updated = [(coefficient * selected + (locator[i] if i < len(locator) else 0)) % p
               for i, coefficient in enumerate(characteristic)]
    for root, label in zip(roots, labels, strict=True):
        assert evaluate(updated, root, p) == label
    actual = sum(evaluate(updated, x, p) in allowed for x in range(p) if x not in roots_set)
    assert actual == hist[selected]
    assert actual <= ((p - len(roots)) * len(allowed)) // p
    return characteristic, locator, selected, hist, actual


def residual_checks():
    count = 0
    for size in range(1, 5):
        for roots in itertools.combinations(range(7), size):
            for labels in itertools.permutations(range(1, size + 1)):
                characteristic, locator, _, hist, _ = select_residual(roots, labels, 7)
                for scale in range(7):
                    actual = sum(
                        (evaluate(locator, x, 7) + scale * evaluate(characteristic, x, 7)) % 7 in labels
                        for x in range(7) if x not in roots)
                    assert actual == hist[scale]
                count += 1
    examples = []
    for size in range(1, 9):
        for seed in range(16):
            # 37 is invertible modulo 251, so all roots in each case are distinct.
            roots = [(seed * 19 + i * 37) % 251 for i in range(size)]
            labels = list(range(1, size + 1))
            shift = seed % size
            labels = labels[shift:] + labels[:shift]
            _, _, scale, hist, actual = select_residual(roots, labels, 251)
            examples.append(dict(size=size, seed=seed, selected_scale=scale,
                                 original_false_preimages=hist[0], selected_false_preimages=actual,
                                 guaranteed_upper_bound=size - 1))
    return dict(exhaustive_field7_configurations=count, field251_configurations=len(examples),
                field251_results=examples)


def placement_checks():
    permutations = list(itertools.permutations(range(3)))
    disconnected = []
    feasible = 0
    for edge_mask in range(1 << 9):
        matchings = [p for p in permutations if all(edge_mask & (1 << (3 * key + slot))
                                                    for key, slot in enumerate(p))]
        if not matchings:
            continue
        feasible += 1
        visited = {matchings[0]}
        work = [matchings[0]]
        while work:
            current = work.pop()
            for target in matchings:
                if target not in visited and sum(a != b for a, b in zip(current, target)) == 2:
                    visited.add(target)
                    work.append(target)
        if len(visited) != len(matchings):
            disconnected.append(dict(edge_mask=edge_mask, edges=edge_mask.bit_count(),
                                     matchings=matchings))
    minimum_edges = min(x['edges'] for x in disconnected)
    assert minimum_edges == 6
    cycles = []
    for size in range(3, 11):
        matchings = []
        for choices in itertools.product(range(2), repeat=size):
            placement = tuple((i + choice) % size for i, choice in enumerate(choices))
            if len(set(placement)) == size:
                matchings.append(placement)
        assert len(matchings) == 2
        movement = sum(a != b for a, b in zip(*matchings))
        assert movement == size
        cycles.append(dict(keys=size, feasible_matchings=2, required_simultaneous_movement=movement))
    return dict(all_three_by_three_graphs=512, graphs_with_perfect_matching=feasible,
                disconnected_under_two_key_swaps=len(disconnected), minimal_edges=minimum_edges,
                minimal_witness=next(x for x in disconnected if x['edges'] == minimum_edges),
                chordless_cycles=cycles)


def sphere_checks():
    digit_bound, dimensions, weight_sum_bound = 4, 3, 2
    base = digit_bound * weight_sum_bound
    spheres = defaultdict(list)
    for vector in itertools.product(range(digit_bound), repeat=dimensions):
        spheres[sum(x * x for x in vector)].append(vector)
    norm = min(spheres, key=lambda k: (-len(spheres[k]), k))
    vectors = spheres[norm]
    codes = sorted(sum(x * base ** i for i, x in enumerate(v)) for v in vectors)
    for a, b, c in itertools.product(codes, repeat=3):
        assert a + b != 2 * c or a == b == c
    assert len(set(codes)) == len(codes)
    # Relation avoidance need not imply independent cache-bank residues.
    no_ap = [0, 4, 9]
    assert all(a + b != 2 * c for a, b, c in itertools.permutations(no_ap, 3))
    assert len(set(x % 4 for x in no_ap)) < len(no_ap)
    return dict(digit_bound=digit_bound, dimensions=dimensions, base=base, norm=norm,
                count=len(codes), universe=base ** dimensions, codes=codes,
                progression_free_cache_collision=no_ap, cache_modulus=4)


def main():
    moment_a, moment_b = [0, 4, 5], [1, 2, 6]
    summaries = lambda values: [len(values), sum(values), sum(x * x for x in values)]
    assert summaries(moment_a) == summaries(moment_b) == [3, 9, 41]
    assert (5 - 1) * (5 - 3) % 8 == 0 and 5 not in [1, 3]
    a, b = [1, 13, 15], [2, 3, 7]
    assert sum(a) % 17 == sum(b) % 17 == 12
    product = lambda values: values[0] * values[1] * values[2] % 17
    assert product(a) == product(b) == 8
    sparse_inverse = []
    for size in [1, 2, 3, 8, 64, 1024]:
        values = [0] * size
        values[-1] = 1
        encoded = [0] * size
        for i in reversed(range(size)):
            encoded[i] = values[i] ^ (encoded[i + 1] if i + 1 < size else 0)
        assert sum(encoded) == size
        sparse_inverse.append(dict(size=size, row_support_max=min(2, size), changed_coordinates=sum(encoded)))
    result = dict(schema=1, evidence_kind='exact finite checks, not timing or formal-kernel verification',
                  moment_collision=dict(a=moment_a, b=moment_b, summary=summaries(moment_a)),
                  sum_product_collision_field17=dict(a=a, b=b, count=3, sum=12, product=8),
                  ring8_false_root=dict(keys=[1, 3], query=5, evaluated_product=0),
                  sparse_inverse=sparse_inverse, sphere=sphere_checks(),
                  placement=placement_checks(), residual=residual_checks())
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
