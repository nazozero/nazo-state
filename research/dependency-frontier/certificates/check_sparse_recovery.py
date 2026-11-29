#!/usr/bin/env python3
"""Independent explicit finite check of first-hole recovery width reduction."""
import hashlib
import itertools
import json
from pathlib import Path


def ideals(down):
    n = len(down)
    return [m for m in range(1 << n)
            if all(not (m >> e & 1) or down[e] & m == down[e] for e in range(n))]


def antichains(down):
    n = len(down)
    return [m for m in range(1 << n)
            if all(not (down[b] >> a & 1) and not (down[a] >> b & 1)
                   for a, b in itertools.combinations([e for e in range(n) if m >> e & 1], 2))]


def main():
    counts = dict(posets_by_size={str(n): 0 for n in range(7)},
                  ideals=0, proper_ideal_width_drop_cases=0, width_two_cases=0,
                  retained_suffix_event_incomparabilities=0)
    def visit(down):
        n = len(down)
        counts['posets_by_size'][str(n)] += 1
        ac = antichains(down)
        width = max(m.bit_count() for m in ac)
        all_ideals = ideals(down)
        counts['ideals'] += len(all_ideals)
        for retained in all_ideals:
            if retained == (1 << n) - 1:
                continue
            hole = next(e for e in range(n) if not (retained >> e & 1))
            assert retained & ((1 << hole) - 1) == (1 << hole) - 1
            suffix = retained & ~((1 << (hole + 1)) - 1)
            for e in range(hole + 1, n):
                if suffix >> e & 1:
                    assert not (down[e] >> hole & 1)
                    assert not (down[hole] >> e & 1)
                    counts['retained_suffix_event_incomparabilities'] += 1
            suffix_width = max(m.bit_count() for m in ac if m & suffix == m)
            assert suffix_width <= width - 1
            counts['proper_ideal_width_drop_cases'] += 1
            if width == 2:
                assert suffix_width <= 1
                counts['width_two_cases'] += 1
        if n < 6:
            for pred in all_ideals:
                visit(down + (pred | (1 << n),))
    visit(())
    # a,b,h,d with a<h and b<d, retained a,b,d.
    down = (0b0001, 0b0010, 0b0101, 0b1010)
    retained = 0b1011
    assert retained in ideals(down)
    assert max(m.bit_count() for m in antichains(down)) == 2
    assert not (down[3] & 1)  # a is NOT below retained suffix event d.
    stale_latest = (3, 4)
    next_dep = (1, 1)
    assert all(next_dep[i] < stale_latest[i] for i in (0, 1))
    # Compact only for this mathematical oracle; stable IDs are not reassigned
    # by a purported recovery algorithm. Relations are a<e, b<d.
    recovered_extension = (0b0001, 0b0010, 0b0110, 0b1001)
    assert max(m.bit_count() for m in antichains(recovered_extension)) == 2
    family = []
    for m in range(1, 9):
        down = tuple(sum(1 << x for x in range(e + 1) if x % 2 == e % 2)
                     for e in range(2 * m))
        kept = sum(1 << e for e in range(1, 2 * m, 2))
        assert all(down[e] & kept == down[e] for e in range(1, 2 * m, 2))
        assert all(down[b] >> a & 1 for a, b in itertools.combinations(range(1, 2 * m, 2), 2))
        family.append({'missing_arrivals': m, 'retained_suffix_events': m,
                       'retained_suffix_width': 1})
    result = {'status': 'all assertions passed', 'counts': counts,
              'negative_controls': {
                  'retained_prefix_need_not_precede_suffix': {
                      'strict_edges': [['a', 'h'], ['b', 'd']],
                      'retained': ['a', 'b', 'd'], 'false_added_edge': ['a', 'd']},
                  'stale_generator_control_rejects_legal_extension': {
                      'old_latest': stale_latest, 'new_parent_stamp': next_dep,
                      'true_recovered_extension_width': 2},
                  'nonprefix_durable_ideal': {'missing': 'a=(1,1)', 'retained': 'b=(0,2)'}},
              'interleaved_chain_controls': family,
              'source_sha256': hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              'full_sparse_restart_algorithm_or_physical_recovery_proved': False}
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == '__main__':
    main()
