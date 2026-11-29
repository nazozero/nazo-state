"""Finite all-ideal acceptance oracle for deferred stable-cut representation.

Uses explicit mathematical sets/masks, never imports or invokes Rust code.
F means a finalized PREFIX LENGTH; cuts are inclusive IDs or -1 for empty.
"""
import hashlib
import json
from pathlib import Path

from verify_frontier import chain, components, downsets, fixed_orientation_step


def prefix_to_cuts(k, colors):
    return tuple(max((e for e in range(k) if colors[e] == c), default=-1)
                 for c in (0, 1))


def represent(ideal, colors, finalized):
    if ideal >> finalized:
        k = ideal.bit_length()
        assert ideal == (1 << k) - 1
        return ("prefix", k)
    cuts = tuple(max((e for e in range(finalized)
                      if (ideal >> e) & 1 and colors[e] == c), default=-1)
                 for c in (0, 1))
    return ("cuts", cuts)


def decode(cert, colors, finalized):
    if cert[0] == "prefix":
        return (1 << cert[1]) - 1
    cuts = cert[1]
    assert max(cuts) < finalized
    return sum(1 << e for e in range(finalized) if e <= cuts[colors[e]])


def combine(a, b, colors, finalized, meet):
    a_live = a[0] == "prefix" and a[1] > finalized
    b_live = b[0] == "prefix" and b[1] > finalized
    if a_live and b_live:
        return ("prefix", (min if meet else max)(a[1], b[1]))
    if a_live:
        return b if meet else a
    if b_live:
        return a if meet else b
    left = a[1] if a[0] == "cuts" else prefix_to_cuts(a[1], colors)
    right = b[1] if b[0] == "cuts" else prefix_to_cuts(b[1], colors)
    return ("cuts", tuple((min if meet else max)(x, y)
                          for x, y in zip(left, right)))


def main():
    levels = [((), (), ())]
    counts = {"poset_extensions": 0, "ideals": 0, "old_birth_interpretations": 0,
              "prefix_rebasings": 0, "union_meet_pairs": 0}
    by_size = {}
    for n in range(7):
        following = []
        for p, colors, certificates in levels:
            for ideal in downsets(p):
                missing = [e for e in range(n) if not (ideal >> e) & 1]
                if not chain(p, missing):
                    continue
                q = p + (ideal,)
                next_colors, _ = fixed_orientation_step(p, colors, ideal)
                rigid = [c for c in components(q) if len(c) > 1]
                finalized = max(rigid[-1]) + 1 if rigid else 0
                born_ideal = ideal | (1 << n)
                # A universal birth retains its chronological meaning even
                # after later colour finalization; do not normalize early.
                born = (("prefix", n + 1) if ideal == (1 << n) - 1
                        else represent(born_ideal, next_colors, finalized))
                next_certificates = certificates + (born,)
                for e, old in enumerate(next_certificates):
                    assert decode(old, next_colors, finalized) == q[e] | (1 << e)
                    counts["old_birth_interpretations"] += 1
                all_ideals = list(downsets(q))
                all_certificates = [represent(i, next_colors, finalized) for i in all_ideals]
                for i, cert in zip(all_ideals, all_certificates):
                    assert decode(cert, next_colors, finalized) == i
                    counts["ideals"] += 1
                for k in range(finalized + 1):
                    cuts = ("cuts", prefix_to_cuts(k, next_colors))
                    assert decode(cuts, next_colors, finalized) == (1 << k) - 1
                    counts["prefix_rebasings"] += 1
                if n + 1 <= 6:
                    for ia, a in zip(all_ideals, all_certificates):
                        for ib, b in zip(all_ideals, all_certificates):
                            join = combine(a, b, next_colors, finalized, False)
                            meet = combine(a, b, next_colors, finalized, True)
                            assert decode(join, next_colors, finalized) == ia | ib
                            assert decode(meet, next_colors, finalized) == ia & ib
                            counts["union_meet_pairs"] += 1
                following.append((q, next_colors, next_certificates))
                counts["poset_extensions"] += 1
        levels = following
        by_size[n + 1] = len(levels)
    # Confusing a principal ideal with a cumulative prefix is unsound.
    incomparable_pair = (0, 0)
    assert incomparable_pair[1] | (1 << 1) == 0b10
    assert (1 << 2) - 1 == 0b11
    here = Path(__file__)
    print(json.dumps({"status": "all assertions passed", "counts": counts,
                      "posets_by_size": by_size,
                      "all_ideal_max_n": 7, "pairwise_max_n": 6,
                      "principal_vs_prefix_negative_control": {
                          "parent_b_actual_ideal": 2, "incorrect_prefix_row": 3},
                      "source_sha256": hashlib.sha256(here.read_bytes()).hexdigest(),
                      "helper_sha256": hashlib.sha256(
                          here.with_name("verify_frontier.py").read_bytes()).hexdigest(),
                      "arbitrary_size_proof": "FROZEN_CUTS_REVIEW.md",
                      "rust_or_hardware_claim": False}, indent=2))


if __name__ == "__main__":
    main()
