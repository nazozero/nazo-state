#!/usr/bin/env python3
"""Independent exact-state check of both positive #16 SAT anchor witnesses.
No solver, original encoder, or original witness checker is imported.
"""
import argparse
import hashlib
import itertools
import json
from collections import Counter, defaultdict
from pathlib import Path


def verify(path):
    raw = path.read_bytes()
    report = json.loads(raw)
    model = report['model']
    slots, residues, moves = model['slots'], model['residues'], model['moves']
    keys = set(range(2 * residues))
    states = [tuple(s) for s in report['selected_states']]
    assert len(states) == len(set(states))
    by_set = defaultdict(list)
    visible = set()
    for state in states:
        assert len(state) == slots
        assert all(x == -1 or x in keys for x in state)
        logical = frozenset(x for x in state if x != -1)
        assert len(logical) == sum(x != -1 for x in state)
        projection = tuple(-1 if x == -1 else x // 2 for x in state)
        assert projection not in visible
        visible.add(projection)
        by_set[logical].append(state)
    expected_sets = {frozenset(s) for k in range(slots + 1)
                     for s in itertools.combinations(keys, k)}
    assert set(by_set) == expected_sets
    costs = Counter()
    for state in states:
        old = frozenset(x for x in state if x != -1)
        requests = [(old - {key}, old - {key}) for key in old]
        if len(old) < slots:
            requests += [(old | {key}, old) for key in keys - old]
        for target, survivors in requests:
            optimum = min(sum(state.index(k) != nxt.index(k) for k in survivors)
                          for nxt in by_set[target])
            assert optimum <= moves
            costs[optimum] += 1
    assert len(states) == report['verification']['selected_states']
    assert sum(costs.values()) == report['verification']['operations_verified']
    return {'file': path.name, 'sha256': hashlib.sha256(raw).hexdigest(),
            'states': len(states), 'logical_sets': len(by_set),
            'requests': sum(costs.values()), 'minimum_moves_histogram': dict(costs)}


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('frozen', type=Path)
    args = parser.parse_args()
    anchors = args.frozen / '16/research/round2-math-foundations/results/origin/anchors'
    print(json.dumps({'schema': 1,
                      'source_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                      'positive_witnesses': [verify(anchors / name) for name in
                                             ['m4-u2-d0.json', 'm4-u3-d1.json']],
                      'negative_anchors': {
                          'm2-u3-d0_and_d1': 'Independent analytic count: four home words for two distinct residues but only two visible full permutations.',
                          'm4-u3-d0': 'Independent analytic unique-hole obstruction from #3 FINITE_K4.md.',
                          'native_proof_replayed_here': False}}, indent=2))
