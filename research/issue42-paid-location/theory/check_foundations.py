#!/usr/bin/env python3
"""Bounded independent specification checks; not native code or a timing test.

The quantification domains are printed so these finite checks cannot be
mistaken for the parameterized proofs in FOUNDATIONS.md.
"""
from itertools import product
import json
from hashlib import sha256
from pathlib import Path

M = 7
INF = None

def phi(anchor, deadline):
    return M if deadline is INF else max(0, min(M - 1, deadline - anchor))

def transfer(a, b, lower):
    if lower == 0 or lower == M:
        return lower
    return phi(b, a + lower)

def main():
    counts = {}
    anchors = range(-2, 3)
    deadlines = [*range(-8, 17), INF]
    count = 0
    for a, b, lower in product(anchors, anchors, range(M + 1)):
        compatible = [d for d in deadlines if phi(a, d) >= lower]
        actual = min(phi(b, d) for d in compatible)
        assert transfer(a, b, lower) == actual
        for d in compatible:
            assert transfer(a, b, lower) <= phi(b, d)
            count += 1
    counts['anchor_transfer_states'] = 25 * (M + 1)
    counts['compatible_deadline_checks'] = count

    # Exact observation-fiber optimum for two old groups and three identities.
    # The observation supplies source lower bounds and source/destination
    # membership, but no native deadlines or stronger source exactness promise.
    fibers = {}
    concrete = 0
    for src in product(range(2), repeat=3):
        for dst in product(range(2), repeat=3):
            for values in product(range(5), repeat=3):
                source_min = [min((v for i, v in enumerate(values) if src[i] == s), default=4) for s in range(2)]
                for bounds in product(*(range(v + 1) for v in source_min)):
                    observation = (src, dst, bounds)
                    exact = [min((v for i, v in enumerate(values) if dst[i] == d), default=4) for d in range(2)]
                    previous = fibers.setdefault(observation, [4, 4])
                    for d in range(2):
                        previous[d] = min(previous[d], exact[d])
                    concrete += 1
    for (src, dst, bounds), optimum in fibers.items():
        law = [min((bounds[src[i]] for i in range(3) if dst[i] == d), default=4) for d in range(2)]
        assert law == optimum
    counts['transport_concrete_states'] = concrete
    counts['transport_observation_fibers'] = len(fibers)

    # Gate-independent state differs only in the unread deadline of b.
    # The observed record a and the same low stale gate cannot certify b.
    now = 5
    first = [('a', 9), ('b', 4)]
    second = [('a', 9), ('b', 8)]
    visible_first = (first[0], 3, ['a', 'b'])
    visible_second = (second[0], 3, ['a', 'b'])
    assert visible_first == visible_second
    assert any(d <= now for _, d in first)
    assert not any(d <= now for _, d in second)

    # One stale low source gate contaminates another otherwise far-future group
    # without a native deadline change. Return the moved record and keep its
    # destination's conservative bound, as permitted by pure departure.
    groups = [[9, 9], [9], [9], [9]]
    bounds = [1, 9, 9, 9]
    for destination in range(1, len(groups)):
        moving = groups[0].pop()
        groups[destination].append(moving)
        bounds[destination] = min(bounds[destination], bounds[0])
        assert bounds[destination] <= min(groups[destination])
        groups[0].append(groups[destination].pop())
    assert bounds == [1, 1, 1, 1]
    assert all(min(group) == 9 for group in groups)
    false_scans = sum(lower <= now < min(group) for lower, group in zip(bounds, groups))
    assert false_scans == 4

    # Machine-width proof boundary, no enormous allocation attempted.
    coordinate_checks = 0
    for bits in (16, 32, 64):
        signed_max = (1 << (bits - 1)) - 1
        for cell_bytes in (4, 8, 64, 128, 16384):
            count = signed_max // cell_bytes
            if count == 0:
                continue
            for cell in {0, count - 1}:
                for slot in range(4):
                    packed = 4 * cell + slot + 1
                    assert 0 < packed <= signed_max
                    assert ((packed - 1) // 4, (packed - 1) % 4) == (cell, slot)
                    coordinate_checks += 1
    counts['coordinate_boundary_checks'] = coordinate_checks
    print(json.dumps({
        'schema': 1,
        'kind': 'finite_semantic_check_not_benchmark',
        'checker_sha256': sha256(Path(__file__).read_bytes()).hexdigest(),
        'time_encoding': {'M': M, 'anchors': [-2, 2], 'finite_deadlines': [-8, 16], 'also_infinity': True},
        'transport_domain': {'identities': 3, 'sources': 2, 'destinations': 2, 'codes': [0, 4], 'empty_min': 4},
        'counts': counts,
        'unread_deadline_counterexample': {'observed_key': 'a', 'now': now, 'states': [first, second], 'shared_gate': 3},
        'transport_debt_counterexample': {'now': now, 'gates': bounds, 'native_deadlines': groups, 'false_scans': false_scans},
        'all_checks_passed': True
    }, indent=2))

if __name__ == '__main__':
    main()
