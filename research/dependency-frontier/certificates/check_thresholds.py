#!/usr/bin/env python3
"""Independent finite oracle for generated two-threshold certificates."""
from __future__ import annotations
import hashlib
import itertools
import json
from pathlib import Path


def join(a, b):
    return (max(a[0], b[0]), max(a[1], b[1]))


def meet(a, b):
    return (min(a[0], b[0]), min(a[1], b[1]))


def le(a, b):
    return a[0] <= b[0] and a[1] <= b[1]


class Thresholds:
    def __init__(self, stamps=(), frozen=0, latest=(0, 0)):
        self.stamps = stamps
        self.frozen = frozen
        self.latest = latest

    def state(self):
        return (self.stamps, self.frozen, self.latest)

    def insert(self, parents):
        n = len(self.stamps)
        if any(p < 0 or p >= n for p in parents):
            return None
        dep = (0, 0)
        for p in parents:
            dep = join(dep, self.stamps[p])
        below = tuple(self.latest[c] <= dep[c] for c in range(2))
        if below == (False, False):
            return None
        if below == (True, True):
            tail_cut = max(self.frozen, *dep)
            assert tail_cut <= n
            if tail_cut == n:
                return Thresholds(self.stamps + ((n + 1, n + 1),),
                                  self.frozen, self.latest), None
            stamp = (dep[0], n + 1)
            return Thresholds(self.stamps + (stamp,), n + 1, (n, n + 1)), 0
        touched = int(below[0])
        own = 1 - touched
        latest = list(self.latest)
        if n > self.frozen:
            latest[touched] = n
        latest[own] = n + 1
        stamp = list(dep)
        stamp[own] = n + 1
        return Thresholds(self.stamps + (tuple(stamp),), n + 1, tuple(latest)), touched


def lattice_closure(old, new_stamp):
    values = set(old)
    pending = [new_stamp] if new_stamp not in values else []
    while pending:
        a = pending.pop()
        if a in values:
            continue
        prior = tuple(values)
        values.add(a)
        for b in prior:
            for c in (join(a, b), meet(a, b)):
                if c not in values:
                    pending.append(c)
    return values


def main():
    max_n = 8
    counts = dict(posets_by_size={str(i): 0 for i in range(max_n + 1)},
                  accepted_insertions=0, rejected_width_three=0,
                  principal_reachability_questions=0, generated_certificates=0,
                  generated_join_meet_pairs=0, exact_ideal_representations=0,
                  retained_certificate_interpretations=0,
                  maximum_generated_family_size=0,
                  generated_empty_noncanonical_pairs=0)

    def explore(down, state, colors, generated, retained):
        n = len(down)
        counts['posets_by_size'][str(n)] += 1
        assert len(colors) == state.frozen
        assert state.latest == tuple(max((e + 1 for e, c in enumerate(colors) if c == i),
                                         default=0) for i in range(2))
        for e, color in enumerate(colors):
            assert state.stamps[e][color] == e + 1
        for e in range(state.frozen, n):
            assert down[e] == (1 << (e + 1)) - 1
            assert state.stamps[e] == (e + 1, e + 1)
        for i in range(2):
            chain = [e for e, c in enumerate(colors) if c == i]
            assert all(down[b] >> a & 1 for a, b in itertools.combinations(chain, 2))
        for y, stamp in enumerate(state.stamps):
            for x, other in enumerate(state.stamps):
                assert le(other, stamp) == bool(down[y] >> x & 1)
                counts['principal_reachability_questions'] += 1
        interpretations = {}
        for cert in generated:
            assert max(cert) <= state.frozen or cert[0] == cert[1]
            mask = sum(1 << e for e, stamp in enumerate(state.stamps) if le(stamp, cert))
            raw = sum(1 << e for e in range(n)
                      if e + 1 <= cert[colors[e] if e < state.frozen else 0])
            assert mask == raw
            interpretations[cert] = mask
            if cert != (0, 0) and mask == 0:
                counts['generated_empty_noncanonical_pairs'] += 1
            counts['generated_certificates'] += 1
        for a in generated:
            for b in generated:
                assert interpretations[join(a, b)] == interpretations[a] | interpretations[b]
                assert interpretations[meet(a, b)] == interpretations[a] & interpretations[b]
                counts['generated_join_meet_pairs'] += 2
        for cert, mask in retained.items():
            assert interpretations[cert] == mask
            counts['retained_certificate_interpretations'] += 1
        counts['maximum_generated_family_size'] = max(
            counts['maximum_generated_family_size'], len(generated))
        ideals = [mask for mask in range(1 << n)
                  if all(not (mask >> e & 1) or down[e] & mask == down[e] for e in range(n))]
        for ideal in ideals:
            cert = (0, 0)
            for e in range(n):
                if ideal >> e & 1:
                    cert = join(cert, state.stamps[e])
            assert interpretations[cert] == ideal
            counts['exact_ideal_representations'] += 1
        assert set(interpretations.values()) == set(ideals)
        if n == max_n:
            return
        for pred in ideals:
            parents = tuple(e for e in range(n) if pred >> e & 1 and not any(
                e != q and pred >> q & 1 and down[q] >> e & 1 for q in range(n)))
            new_down = down + (pred | (1 << n),)
            valid = not any(all(not (new_down[b] >> a & 1) and not (new_down[a] >> b & 1)
                                for a, b in itertools.combinations(triple, 2))
                            for triple in itertools.combinations(range(n + 1), 3))
            before = state.state()
            result = state.insert(parents)
            assert (result is not None) == valid
            assert state.state() == before
            if result is None:
                counts['rejected_width_three'] += 1
                continue
            nxt, touched = result
            new_colors = colors if touched is None else colors + \
                (touched,) * (n - state.frozen) + (1 - touched,)
            assert new_colors[:len(colors)] == colors
            new_generated = lattice_closure(generated, nxt.stamps[-1])
            counts['accepted_insertions'] += 1
            explore(new_down, nxt, new_colors, new_generated, interpretations)

    explore((), Thresholds(), (), {(0, 0)}, {})
    # Explicit raw-input and semantic-equality/inclusion counterexamples.
    a, b = (1, 1), (0, 2)
    arbitrary_raw = (1, 0)
    assert not le(a, arbitrary_raw)  # Raw-color meaning would nevertheless contain a.
    ghost_empty = meet(a, b)
    assert ghost_empty == (0, 1)
    assert not le(ghost_empty, (0, 0))
    assert all(not le(x, ghost_empty) and not le(x, (0, 0)) for x in (a, b))
    output = {'status': 'all assertions passed', 'counts': counts,
              'source_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              'negative_controls': {
                  'raw_pair_membership_is_not_general_stamp_dominance': {
                      'event_a_stamp': a, 'supplied_raw_color_pair': arbitrary_raw},
                  'semantic_inclusion_is_not_coordinate_order_for_general_generated_certs': {
                      'empty_1': ghost_empty, 'empty_2': (0, 0)}},
              'construction_state': 'event principal stamps + finalized boundary + two latest levels',
              'per_event_color_index_in_constructing_algorithm': False,
              'color_oracle_used_only_for_independent_validation': True,
              'worldwide_originality_or_concurrent_protocol_claim': False}
    print(json.dumps(output, indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
