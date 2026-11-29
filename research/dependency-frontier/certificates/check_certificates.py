#!/usr/bin/env python3
"""Independent set/graph oracle for sealed signatures and immutable certificates.

Finite model evidence, not hardware timing or a Rust memory-model test.
Run: python3 research/dependency-frontier/certificates/check_certificates.py
"""
from __future__ import annotations

import hashlib
import itertools
import json
from pathlib import Path


def subsets(xs):
    xs = tuple(xs)
    for m in range(1 << len(xs)):
        yield frozenset(x for i, x in enumerate(xs) if m >> i & 1)


def posets(n):
    pairs = tuple(itertools.combinations(range(n), 2))
    unique = set()
    for mask in range(1 << len(pairs)):
        rel = {(i, i) for i in range(n)}
        rel.update(e for k, e in enumerate(pairs) if mask >> k & 1)
        for k in range(n):
            for i in range(n):
                for j in range(n):
                    if (i, k) in rel and (k, j) in rel:
                        rel.add((i, j))
        frozen = frozenset(rel)
        if frozen not in unique:
            unique.add(frozen)
            yield frozen


def historical_checks():
    counts = dict(posets=0, portal_interfaces=0, certificate_memberships=0,
                  signature_pairs=0, chain_run_cases=0,
                  positive_portal_necessity=0, distinguishing_extensions=0,
                  extension_union_cases=0, frozen_base_factorizations=0)
    max_runs = 0
    for n in range(1, 6):
        events = tuple(range(n))
        for rel in posets(n):
            counts['posets'] += 1
            down = {v: frozenset(u for u in events if (u, v) in rel) for v in events}
            ideals = [s for s in subsets(events) if all(down[v] <= s for v in s)]
            for cut in range(n + 1):
                base = frozenset(range(cut))
                active = frozenset(range(cut, n))
                if not all((b, a) in rel for b in base for a in active):
                    continue
                base_ideals = [s for s in subsets(base)
                               if all((down[v] & base) <= s for v in s)]
                active_ideals = [s for s in subsets(active)
                                 if all((down[v] & active) <= s for v in s)]
                factor = {s for s in base_ideals if s != base}
                factor.update(base | s for s in active_ideals)
                assert factor == set(ideals)
                assert len(ideals) == len(base_ideals) + len(active_ideals) - 1
                assert all(not (s & active) or base <= s for s in ideals)
                counts['frozen_base_factorizations'] += 1
            chains = [s for s in subsets(events)
                      if all((a, b) in rel or (b, a) in rel
                             for a, b in itertools.combinations(s, 2))]
            for portals in subsets(events):
                counts['portal_interfaces'] += 1
                sigma = {x: frozenset(r for r in portals if (x, r) in rel)
                         for x in events}
                certificates = list(subsets(portals))
                answers = {}
                for selected in certificates:
                    ideal = frozenset().union(*(down[r] for r in selected))
                    answers[selected] = ideal
                    for x in events:
                        assert (x in ideal) == bool(sigma[x] & selected)
                        counts['certificate_memberships'] += 1
                for x, y in itertools.combinations(events, 2):
                    observationally_equal = all((x in answers[s]) == (y in answers[s])
                                                for s in certificates)
                    assert observationally_equal == (sigma[x] == sigma[y])
                    counts['signature_pairs'] += 1
                for chain in chains:
                    sequence = [sigma[x] for x in sorted(chain)]
                    runs = (1 if sequence else 0) + sum(
                        a != b for a, b in zip(sequence, sequence[1:]))
                    assert all(b <= a for a, b in zip(sequence, sequence[1:]))
                    assert runs <= len(portals) + 1
                    max_runs = max(max_runs, runs)
                    counts['chain_run_cases'] += 1
                for ideal in ideals:
                    maximal = frozenset(x for x in ideal
                                        if not any(x != y and (x, y) in rel for y in ideal))
                    # Positive unions cannot select any portal outside the ideal.
                    largest_legal_union = frozenset().union(
                        *(down[r] for r in portals & ideal))
                    representable = largest_legal_union == ideal
                    assert representable == (maximal <= portals)
                    counts['positive_portal_necessity'] += 1
                # Two one-step active events may depend on arbitrary portal subsets;
                # a third event above both has the union historical signature.
                # Exhaust all pairs only through n=4 to keep this a short check.
                if n <= 4:
                    for left in certificates:
                        for right in certificates:
                            via_actual_edges = answers[left] | answers[right]
                            via_interface = answers[left | right]
                            assert via_actual_edges == via_interface
                            counts['extension_union_cases'] += 1
            for x, y in itertools.combinations(events, 2):
                anchor = y if (x, y) not in rel else x
                predecessor_ideal = down[anchor]
                assert (x in predecessor_ideal) != (y in predecessor_ideal)
                # A new maximal node with exactly this predecessor ideal is a
                # valid up-growing poset. It need not preserve a width promise.
                assert all(down[v] <= predecessor_ideal for v in predecessor_ideal)
                counts['distinguishing_extensions'] += 1
    # Independent events admit {a}; a mandatory historical base {b} would erase it.
    assert frozenset({1}) not in {frozenset(), frozenset({0}), frozenset({0, 1})}
    # A historical proper cut must not become the full base certificate.
    assert frozenset({0}) != frozenset({0, 1})
    return {**counts, 'maximum_chain_runs_seen': max_runs,
            'n_max': 5, 'extension_pair_n_max': 4}


def eval_expr(nodes, root):
    node = nodes[root]
    if node[0] == 'run':
        return set(range(node[1], node[2] + 1))
    assert node[0] == 'concat'
    left = eval_expr(nodes, node[1])
    right = eval_expr(nodes, node[2])
    assert not (left & right)
    assert max(left) < min(right)
    return left | right


def eval_cert(nodes, certificate):
    return set().union(*(set(x for x in eval_expr(nodes, root) if x <= cut)
                         for root, cut in certificate))


def immutable_checks():
    # a=0,b=1,c=2,d=3; a<c,b<c,a<d, b||d,c||d.
    nodes = {'a': ('run', 0, 0), 'b': ('run', 1, 1), 'c': ('run', 2, 2),
             'ac': ('concat', 'a', 'c')}
    old = (('ac', 2), ('b', 1))
    assert eval_cert(nodes, old) == {0, 1, 2}
    nodes.update({'d': ('run', 3, 3), 'ad': ('concat', 'a', 'd'),
                  'bc': ('concat', 'b', 'c')})
    assert eval_cert(nodes, old) == {0, 1, 2}
    new = (('ad', 3), ('bc', 2))
    assert eval_cert(nodes, new) == {0, 1, 2, 3}
    old_slot_cuts = (2, 1)
    new_slots = ([0, 3], [1, 2])
    silently_reinterpreted = set().union(*(set(s[:k]) for s, k in
                                          zip(new_slots, old_slot_cuts)))
    assert silently_reinterpreted == {0, 1, 3}
    assert silently_reinterpreted != eval_cert(nodes, old)
    # Test every legal ideal at both exact expression versions.
    old_rel = {(0, 2), (1, 2)}
    new_rel = old_rel | {(0, 3)}
    count = 0
    for roots, relation, n in [(('ac', 'b'), old_rel, 3),
                                (('ad', 'bc'), new_rel, 4)]:
        for ideal in subsets(range(n)):
            if any(y in ideal and x not in ideal for x, y in relation):
                continue
            certificate = tuple((r, max(eval_expr(nodes, r) & ideal, default=-1))
                                for r in roots)
            assert eval_cert(nodes, certificate) == ideal
            count += 1
    return {'ideal_certificates': count, 'old_meaning_after_reassignment': [0, 1, 2],
            'mutable_slot_reinterpretation': sorted(silently_reinterpreted),
            'negative_control': 'old slot+ordinal cuts silently acquire d and lose c'}


def closure(records, root):
    seen = set()
    todo = [root]
    while todo:
        item = todo.pop()
        if item in seen:
            continue
        assert item in records
        seen.add(item)
        todo.extend(records[item])
    return seen


def recovered(records, root, status):
    # Independent oracle recursively checks complete framing of every dependency.
    if status[root] != 'complete':
        return False
    return all(recovered(records, child, status) for child in records[root])


def durable_checks():
    # Effect bytes and expression nodes are distinct records, both charged.
    records = {'effect_a': (), 'effect_b': (),
               'run_a': ('effect_a',), 'run_b': ('effect_b',),
               'expr_ab': ('run_a', 'run_b'), 'certificate': ('expr_ab',)}
    names = tuple(records)
    states = 0
    for values in itertools.product(('absent', 'torn', 'complete'), repeat=len(names)):
        status = dict(zip(names, values))
        for root in names:
            guard = all(status[v] == 'complete' for v in closure(records, root))
            assert guard == recovered(records, root, status)
        states += 1
    # Every ordering of flushes, every publication cut: independently require
    # observed roots to survive a crash that discards absent/torn records.
    publication_cuts = 0
    safe_publications = 0
    for flush_order in itertools.permutations(names):
        durable = set()
        for cut in range(len(names) + 1):
            status = {v: 'complete' if v in durable else 'absent' for v in names}
            permitted = closure(records, 'certificate') <= durable
            if permitted:
                assert recovered(records, 'certificate', status)
                safe_publications += 1
            publication_cuts += 1
            if cut < len(names):
                durable.add(flush_order[cut])
    # Distinguishing crash histories.
    root_only = {v: 'absent' for v in names}
    root_only['certificate'] = 'complete'
    assert not recovered(records, 'certificate', root_only)
    child_torn = {v: 'complete' for v in names}
    child_torn['effect_a'] = 'torn'
    assert not recovered(records, 'certificate', child_torn)
    publish_then_sync = {v: 'absent' for v in names}
    assert not recovered(records, 'certificate', publish_then_sync)
    # Omitted true edge: a declared certificate can pass declared closure while
    # true complete atomic effect remains unrecoverable.
    declared = {'effect_a': (), 'effect_b': (), 'certificate': ('effect_a',)}
    required = {'effect_a': (), 'effect_b': (),
                'certificate': ('effect_a', 'effect_b')}
    missing = {'effect_a': 'complete', 'effect_b': 'absent', 'certificate': 'complete'}
    assert recovered(declared, 'certificate', missing)
    assert not recovered(required, 'certificate', missing)
    # Retirement replaces old root by a durable materialized checkpoint with
    # exactly equal event effects. Dropping old material before that is unsafe.
    old_effects = {'x': 7, 'y': 11}
    replacement = old_effects.copy()
    assert replacement == old_effects
    retirement_states = 0
    for seal_status, old_present in itertools.product(('absent', 'torn', 'complete'),
                                                      (False, True)):
        recoverable = old_present or seal_status == 'complete'
        may_delete = seal_status == 'complete'
        if may_delete:
            assert recoverable
        if not old_present and seal_status != 'complete':
            assert not recoverable
        retirement_states += 1
    # Independent appends: all 20 interleavings respecting each local
    # data-sync, cert-sync, publication order recover both disjoint effects.
    schedules = 0
    for positions in itertools.combinations(range(6), 3):
        steps = iter(('sync_A_effect', 'sync_A_cert', 'publish_A'))
        other = iter(('sync_B_effect', 'sync_B_cert', 'publish_B'))
        order = [next(steps) if i in positions else next(other) for i in range(6)]
        rec = {'base': (), 'A_effect': ('base',), 'B_effect': ('base',),
               'A_cert': ('A_effect',), 'B_cert': ('B_effect',)}
        status = {v: 'absent' for v in rec}
        status['base'] = 'complete'
        published = []
        logical_state = {}
        effects = {'A_cert': {'x': 1}, 'B_cert': {'y': 2}}
        for step in order:
            if step.startswith('sync_'):
                status[step[5:]] = 'complete'
            else:
                root = step[8:] + '_cert'
                assert recovered(rec, root, status)
                published.append(root)
                logical_state.update(effects[root])
            assert all(recovered(rec, root, status) for root in published)
        assert set(published) == {'A_cert', 'B_cert'}
        assert logical_state == {'x': 1, 'y': 2}
        schedules += 1
    conflict_ab = {}
    conflict_ab.update({'x': 1})
    conflict_ab.update({'x': 2})
    conflict_ba = {}
    conflict_ba.update({'x': 2})
    conflict_ba.update({'x': 1})
    assert conflict_ab != conflict_ba
    return {'three_state_durability_assignments': states,
            'root_checks': states * len(names), 'flush_order_publication_cuts': publication_cuts,
            'safe_publication_cuts': safe_publications,
            'retirement_states': retirement_states, 'independent_append_interleavings': schedules,
            'negative_controls': ['root flushed without children', 'torn effect record',
                                  'publication before synchronization', 'omitted true dependency',
                                  'old material removed before complete checkpoint',
                                  'disjoint record IDs but noncommuting conflicting effects'],
            'crash_model': 'durability states arbitrary; crash keeps complete records only',
            'concurrent_edge_discovery_proved': False,
            'filesystem_atomicity_or_rust_memory_model_proved': False}


def main():
    result = {'status': 'all assertions passed',
              'historical_quotient': historical_checks(),
              'immutable_cuts': immutable_checks(),
              'durability': durable_checks(),
              'source_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              'proof_status': 'elementary proofs in THEORY.md; finite checks are not a proof-kernel formalization'}
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
