#!/usr/bin/env python3
"""Independent finite check of the untagged adaptive-two-clock proposal.

No imports from the team's implementations. Direct subset/poset oracle,
all naturally labelled width-two ideal extensions through MAX_N, all generated
max/min vectors and retained historical meanings. Not a benchmark.
"""
import json
from pathlib import Path

MAX_N = 6
counts = [0] * (MAX_N + 1)
checks = {"principal_comparisons": 0, "ideal_encodings": 0,
          "generated_pair_operations": 0, "retained_memberships": 0,
          "parent_aggregations": 0, "width_three_rejections": 0}


def le(a, b):
    return a[0] <= b[0] and a[1] <= b[1]


def join(a, b):
    return max(a[0], b[0]), max(a[1], b[1])


def meet(a, b):
    return min(a[0], b[0]), min(a[1], b[1])


def ideal(mask, down):
    return all(not (mask >> i & 1) or down[i] & ~mask == 0
               for i in range(len(down)))


def legal_extension(mask, down):
    """Old incomparable-to-new set must be a chain to retain width <=2."""
    outside = [i for i in range(len(down)) if not mask >> i & 1]
    return all(down[j] >> i & 1 for j in outside for i in outside if i < j)


def vector_for(mask, vectors):
    result = (0, 0)
    for i, vector in enumerate(vectors):
        if mask >> i & 1:
            result = join(result, vector)
    return result


def advance(down, vectors, colors, frozen, tops, mask):
    """Proposal uses only vectors, the two frozen tops, and tail boundary."""
    n = len(vectors)
    dependency = vector_for(mask, vectors)
    # The maximal parent set and all-predecessor list must agree, independently.
    maxima = mask
    for p in range(n):
        if mask >> p & 1:
            maxima &= ~(down[p] & ~(1 << p))
    assert vector_for(maxima, vectors) == dependency
    checks["parent_aggregations"] += 1
    below = [p is None or le(vectors[p], dependency) for p in tops]
    if not any(below):
        return None
    next_colors = list(colors)
    next_tops = list(tops)
    if all(below) and (n == frozen or min(dependency) == n):
        next_colors.append(None)
        fresh = (n + 1, n + 1)
        next_frozen = frozen
    else:
        touched = 0 if all(below) or not below[0] else 1
        own = 1 - touched
        for i in range(frozen, n):
            assert next_colors[i] is None
            next_colors[i] = touched
        next_colors.append(own)
        if n > frozen:
            next_tops[touched] = n - 1
        next_tops[own] = n
        fresh_list = list(dependency)
        fresh_list[own] = n + 1
        fresh = tuple(fresh_list)
        next_frozen = n + 1
    return (vectors + (fresh,), tuple(next_colors), next_frozen,
            tuple(next_tops))


def check_state(down, vectors, colors, frozen, tops, retained):
    n = len(down)
    counts[n] += 1
    assert all(colors[i] is not None for i in range(frozen))
    assert all(colors[i] is None for i in range(frozen, n))
    for j in range(n):
        for i in range(n):
            assert le(vectors[i], vectors[j]) == bool(down[j] >> i & 1)
            checks["principal_comparisons"] += 1
            if i < j and colors[i] is not None and colors[i] == colors[j]:
                assert down[j] >> i & 1

    certs = dict(retained)
    certs[(0, 0)] = 0
    for mask in range(1 << n):
        if not ideal(mask, down):
            continue
        cert = vector_for(mask, vectors)
        assert cert not in certs or certs[cert] == mask
        certs[cert] = mask
        checks["ideal_encodings"] += 1

    # Saturate the finite vector grid under both operations, including aliases.
    changed = True
    while changed:
        changed = False
        prior = list(certs.items())
        for a, mask_a in prior:
            for b, mask_b in prior:
                for c, expected in ((join(a, b), mask_a | mask_b),
                                    (meet(a, b), mask_a & mask_b)):
                    checks["generated_pair_operations"] += 1
                    if c in certs:
                        assert certs[c] == expected
                    else:
                        certs[c] = expected
                        changed = True

    for cert, expected in certs.items():
        assert max(cert) <= frozen or cert[0] == cert[1]
        stamp_decode = sum(1 << i for i in range(n) if le(vectors[i], cert))
        color_decode = sum(1 << i for i in range(n)
                           if i + 1 <= cert[colors[i] if colors[i] is not None else 0])
        assert stamp_decode == color_decode == expected
        for i in range(n):
            if not expected >> i & 1:
                allowed = (0, 1) if colors[i] is None else (colors[i],)
                assert all(cert[c] < i + 1 for c in allowed)
        checks["retained_memberships"] += n

    if n == MAX_N:
        return
    for mask in range(1 << n):
        if not ideal(mask, down):
            continue
        result = advance(down, vectors, colors, frozen, tops, mask)
        if not legal_extension(mask, down):
            assert result is None
            checks["width_three_rejections"] += 1
            continue
        assert result is not None
        check_state(down + (mask | (1 << n),), *result, certs)


check_state((), (), (), 0, (None, None), {})
assert counts == [1, 1, 2, 6, 23, 102, 497]
a, b = (1, 1), (0, 2)
def two_event_decode(cert):
    return int(le(a, cert)) + 2 * int(le(b, cert))
assert meet(a, b) == (0, 1)
assert two_event_decode((0, 1)) == two_event_decode((0, 0)) == 0
assert not le((0, 1), (0, 0))
assert two_event_decode((1, 0)) == 0
assert two_event_decode(join((1, 0), (0, 1))) == 1
receipt = {
    "status": "pass", "max_events": MAX_N,
    "naturally_labelled_width_two_prefixes": counts,
    "checks": checks,
    "negative_control": {
        "a": [1, 1], "independent_b": [0, 2],
        "meet_empty_alias": [0, 1], "canonical_empty": [0, 0],
        "raw_vector_inclusion_is_not_semantic_ideal_inclusion": True,
        "arbitrary_raw_empty_vectors_can_have_nonempty_maximum": True,
    },
    "limitations": [
        "Finite independent consistency check, not proof of unbounded theorem.",
        "No arbitrary edges between old events, deletion, concurrency, or crash model.",
        "No performance benchmark and no global novelty conclusion.",
    ],
}
output = Path(__file__).with_name("untagged-thresholds-results.json")
output.write_text(json.dumps(receipt, indent=2) + "\n")
print(json.dumps(receipt))
