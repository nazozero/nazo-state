#!/usr/bin/env python3
"""Independent finite checks of the parameterized selector-capacity proof."""
from itertools import product
import hashlib
import json
from pathlib import Path


def decode(slots, selector, gap):
    boundary = selector * (gap + 1) + gap
    return {(q, int(i >= boundary)): value for i, item in enumerate(slots)
            if item is not None for q, value in [item]}


def check_image(slots, selector, gap, expected):
    decoded = decode(slots, selector, gap)
    assert decoded == expected
    assert len(decoded) == sum(x is not None for x in slots)
    n0 = sum(h == 0 for q, h in expected)
    n1 = len(expected) - n0
    assert selector == n0 // (gap + 1)
    assert all(x is not None for x in slots[:n0])
    assert all(x is None for x in slots[n0:len(slots)-n1])
    assert all(x is not None for x in slots[len(slots)-n1:])


def movement(old, new, deleted=None):
    before = {item[1]: i for i, item in enumerate(old) if item is not None}
    after = {item[1]: i for i, item in enumerate(new) if item is not None}
    return sum(after[v] != i for v, i in before.items() if v != deleted)


def main():
    cover_cases = configurations = insertions = deletions = 0
    maximum_moves = 0
    for m in range(1, 65):
        for c in range(1, m + 1):
            g = m - c
            bound = (c + g + 1) // (g + 1)
            covered = set()
            for j in range(bound):
                a0, a1 = j * (g + 1) + g, m - (j * (g + 1) + g)
                assert min(a0, a1) >= 0
                got = {k for k in range(c + 1) if k <= a0 and c - k <= a1}
                assert len(got) <= g + 1
                assert not (got & covered)
                covered |= got
            assert covered == set(range(c + 1))
            # Every possible local partition, allowing invalid cells, has
            # at most g+1 admissible home-count values.
            for a0 in range(m + 1):
                for a1 in range(m - a0 + 1):
                    interval = max(0, min(c, a0) - max(0, c - a1) + 1)
                    assert interval <= g + 1
            cover_cases += 1
    for m in range(1, 13):
        for c in range(1, m + 1):
            g = m - c
            for n0 in range(c + 1):
                for n1 in range(c - n0 + 1):
                    # Same q can occur in both homes with different payloads.
                    left = [(q, ('old', 0, q)) for q in range(n0)]
                    right = [(q, ('old', 1, q)) for q in range(n1)]
                    slots = left + [None] * (m - n0 - n1) + right
                    ref = {(q, h): ('old', h, q) for h, n in [(0,n0),(1,n1)] for q in range(n)}
                    check_image(slots, n0 // (g+1), g, ref)
                    configurations += 1
                    if len(ref) < c:
                        for h in (0,1):
                            new = slots.copy()
                            q = m + 1
                            pos = n0 if h == 0 else m - n1 - 1
                            assert new[pos] is None
                            value = ('new',h,q)
                            new[pos] = (q,value)
                            after = ref | {(q,h):value}
                            check_image(new, (n0 + (h==0)) // (g+1), g, after)
                            assert movement(slots,new) == 0
                            insertions += 1
                    for key, payload in ref.items():
                        q,h = key
                        pos = next(i for i,item in enumerate(slots) if item is not None and item[1] == payload)
                        boundary = n0-1 if h==0 else m-n1
                        new = slots.copy()
                        removed = new[pos]
                        new[pos] = None
                        if boundary != pos:
                            new[pos],new[boundary] = new[boundary],None
                        after = {k:v for k,v in ref.items() if k!=key}
                        check_image(new, (n0 - (h==0)) // (g+1), g, after)
                        assert removed == (q,payload)
                        moves = movement(slots,new,payload)
                        assert moves <= 1
                        maximum_moves = max(maximum_moves,moves)
                        deletions += 1
    # Check full H-home count vectors independently by product enumeration.
    full_home_cases = 0
    from math import comb
    for m in range(1,8):
        for homes in range(2,6):
            compositions = {v for v in product(range(m+1), repeat=homes) if sum(v)==m}
            assert len(compositions)==comb(m+homes-1,homes-1)
            for a in compositions:
                assert [v for v in compositions if all(x<=y for x,y in zip(v,a))]==[a]
            full_home_cases += 1
    print(json.dumps({'source_sha256':hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        'binary_cover_cases':cover_cases,'packed_configurations':configurations,
        'insertions':insertions,'deletions':deletions,'maximum_survivor_moves':maximum_moves,
        'full_H_home_cases':full_home_cases,'parameterized_proof':'SELECTOR_CAPACITY.md',
        'scope':'record-local decoder only; arbitrary-universe theorem is proved in text, not by these finite checks'},indent=2))


if __name__ == '__main__':
    assert __debug__, 'run without -O'
    main()
