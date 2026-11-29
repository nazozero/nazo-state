#!/usr/bin/env python3
"""Independent set-based check of frozen RIR identities and J(6,3) coloring."""
from itertools import combinations
import hashlib
import json
from math import comb
from pathlib import Path


def main():
    basis_checks = 0
    pending_checks = 0
    shapes = []
    for k in range(1, 6):
        universe = range(2 * k)
        slots = [frozenset(t) for t in combinations(universe, k)]
        for d in range(k):
            f = sum(comb(k, i) for i in range(d + 1))
            h = sum(comb(2 * k, i) for i in range(d + 1))
            far_counts = set()
            for s in slots:
                local_subsets = [frozenset(u) for r in range(d + 1) for u in combinations(sorted(s), r)]
                raw_count = 0
                for t in slots:
                    first = sum((-1) ** len(u) for u in local_subsets if not (u & t))
                    distance = len(s - t)
                    correction = ((-1) ** (d + 1) * comb(distance - 1, d)) if distance > d else 0
                    assert first + correction == int(s == t)
                    assert first % 2 == int(distance == 0 or (distance > d and comb(distance - 1, d) % 2 == 1))
                    raw_count += int(distance > d and comb(distance - 1, d) % 2 == 1)
                    basis_checks += 1
                    pending_checks += 1
                far_counts.add(raw_count)
            assert len(far_counts) == 1
            q = f + far_counts.pop()
            assert q >= 2
            shapes.append({'k': k, 'd': d, 'L': len(slots), 'H': h, 'F': f, 'Q': q})
    triples = [frozenset(t) for t in combinations(range(6), 3)]
    groups = []
    for indices in combinations(range(20), 4):
        if all(len(triples[i] & triples[j]) <= 1 for i, j in combinations(indices, 2)):
            groups.append(sum(1 << i for i in indices))
    assert len(groups) == 30
    visits = 0

    def cover(remaining):
        nonlocal visits
        visits += 1
        if not remaining:
            return []
        pivot = remaining & -remaining
        for group in groups:
            if group & pivot and group & remaining == group:
                rest = cover(remaining ^ group)
                if rest is not None:
                    return [group] + rest
        return None

    assert cover((1 << 20) - 1) is None
    colors = [sum(t) % 6 for t in triples]
    for i, j in combinations(range(20), 2):
        assert len(triples[i] & triples[j]) != 2 or colors[i] != colors[j]
    # Counterexample to using raw/current data with stale or partially written hints.
    pair_old = {'a': 0, 'b': 0, 'parity': 0}
    raw_first = dict(pair_old, b=1)
    hint_first = dict(pair_old, parity=1)
    assert raw_first['parity'] ^ raw_first['b'] == 1
    assert hint_first['parity'] ^ hint_first['b'] == 1
    result = {'status': 'passed', 'scope': 'frozen restricted identity/locality claims only',
              'basis_coefficients': basis_checks, 'pending_coefficients': pending_checks,
              'shape_counts': shapes, 'johnson_6_3': {'legal_quadruples': len(groups),
                 'complete_five_group_cover_nodes': visits, 'five_group_cover': False,
                 'six_coloring': colors},
              'partial_parity_ghost': {'raw_first': raw_first, 'hint_first': hint_first,
                                      'target_always_zero': True, 'decoded_target': 1},
              'H5_weight2_UNSAT_verified': False,
              'source_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest()}
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
