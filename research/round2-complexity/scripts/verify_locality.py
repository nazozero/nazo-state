#!/usr/bin/env python3
"""Independent finite check for the known J(6,3) coloring obstruction.

No project implementation or other verifier is imported. All 4- and 5-subsets
of the 20 vertices are examined. If alpha=4, a five-coloring would be an exact
cover by five legal 4-sets. The exhaustive recursion branches on every legal
group containing a selected uncovered vertex; choosing the most constrained
vertex changes only the order, not the search space. The known upper bound is
checked separately using color(S)=sum(S) mod 6.

This verifies a finite instance of a classical result, not a new theorem or a
general-purpose KV lower bound. See REVIEW-LOCALITY.md for the full model.
"""

from __future__ import annotations

import argparse
from collections import Counter
from datetime import datetime, timezone
from hashlib import sha256
from itertools import combinations
import json
from math import comb
from pathlib import Path
import platform


def check() -> dict:
    k, d = 3, 1
    vertices = list(combinations(range(2 * k), k))
    vertex_bits = [sum(1 << i for i in vertex) for vertex in vertices]
    length = len(vertices)

    def independent(indices: tuple[int, ...] | list[int]) -> bool:
        return all(
            k - (vertex_bits[a] & vertex_bits[b]).bit_count() > d
            for a, b in combinations(indices, 2)
        )

    groups4 = [
        sum(1 << i for i in indices)
        for indices in combinations(range(length), 4)
        if independent(indices)
    ]
    groups5 = [
        sum(1 << i for i in indices)
        for indices in combinations(range(length), 5)
        if independent(indices)
    ]
    if not groups4 or groups5:
        raise AssertionError("The exhaustive alpha=4 check disagrees.")

    groups_at = [
        [group for group in groups4 if (group >> i) & 1]
        for i in range(length)
    ]
    trace: list[dict] = []

    def cover(remaining: int, depth: int = 0) -> list[int] | None:
        node: dict = {"remaining": remaining, "depth": depth}
        trace.append(node)
        if not remaining:
            node["complete_cover"] = True
            return []
        choices = [
            (i, [group for group in groups_at[i] if group & remaining == group])
            for i in range(length)
            if (remaining >> i) & 1
        ]
        pivot, options = min(choices, key=lambda choice: len(choice[1]))
        node.update(pivot=pivot, options=options)
        for group in options:
            suffix = cover(remaining ^ group, depth + 1)
            if suffix is not None:
                return [group, *suffix]
        return None

    five_cover = cover((1 << length) - 1)

    # A short human-checkable certificate after relabeling the first class to
    # the unique 4-triple Pasch configuration. This does not prune the full
    # negative search above, which still visits all 43 nodes independently.
    canonical = [(0, 1, 2), (0, 3, 4), (1, 3, 5), (2, 4, 5)]
    first = sum(1 << vertices.index(vertex) for vertex in canonical)
    assert first in groups4
    remainder = ((1 << length) - 1) ^ first
    second_pivot = vertices.index((0, 1, 4))

    def decode_mask(mask: int) -> list[tuple[int, ...]]:
        return [vertex for i, vertex in enumerate(vertices) if (mask >> i) & 1]

    hand_cases = []
    for second in groups_at[second_pivot]:
        if second & remainder != second:
            continue
        after_second = remainder ^ second
        choices = [
            (i, [group for group in groups_at[i] if group & after_second == group])
            for i in range(length)
            if (after_second >> i) & 1
        ]
        third_pivot, options = min(choices, key=lambda choice: len(choice[1]))
        assert len(options) == 1
        third = options[0]
        after_third = after_second ^ third
        triangle = next(
            triple
            for triple in combinations(
                [i for i in range(length) if (after_third >> i) & 1], 3
            )
            if all(
                k - (vertex_bits[a] & vertex_bits[b]).bit_count() <= d
                for a, b in combinations(triple, 2)
            )
        )
        hand_cases.append({
            "second_group": decode_mask(second),
            "third_pivot": vertices[third_pivot],
            "forced_third_group": decode_mask(third),
            "remaining_triangle": [vertices[i] for i in triangle],
        })
    assert len(hand_cases) == 3

    # This algebraic construction is separate from the negative exact-cover
    # search. Adjacent triples swap a and b with 0 < abs(a-b) < 6, so their
    # sums have distinct residues modulo 6.
    color_classes = [
        [i for i, vertex in enumerate(vertices) if sum(vertex) % (2 * k) == color]
        for color in range(2 * k)
    ]
    assert all(color_classes)
    assert sorted(i for group in color_classes for i in group) == list(range(length))
    assert all(independent(group) for group in color_classes)

    # Verify every recovery equation as a vector of coefficients over GF(2),
    # hence for every possible independent input, without random samples.
    equations = 0
    for group in color_classes:
        parity_row = sum(1 << i for i in group)
        for target in group:
            coefficients = parity_row
            for other in group:
                if target != other:
                    assert k - (vertex_bits[target] & vertex_bits[other]).bit_count() > d
                    coefficients ^= 1 << other
            assert coefficients == 1 << target
            equations += 1

    alpha = 4
    cardinality_bound = (length + alpha - 1) // alpha
    lower = cardinality_bound if five_cover is not None else cardinality_bound + 1
    upper = len(color_classes)
    return {
        "schema": "nazo-state-locality-review-v1",
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "python": platform.python_version(),
        "script_sha256": sha256(Path(__file__).read_bytes()).hexdigest(),
        "scope": "finite classical J(6,3) instance; no hardware measurement",
        "independence": "no project implementation, other verifier, or external solver imported",
        "parameters": {"k": k, "d": d, "L": length, "coordinate_labels": "0..5"},
        "vertices": vertices,
        "enumeration": {
            "four_subsets_tested": comb(length, 4),
            "five_subsets_tested": comb(length, 5),
            "legal_four_groups": len(groups4),
            "legal_five_groups": len(groups5),
            "four_group_vertex_masks": groups4,
            "alpha": alpha,
            "alpha_reason": "a legal 4-set exists; every 5-set fails; larger legal sets would contain a legal 5-set",
        },
        "packing_upper_bound": comb(2 * k, k - d) // comb(k, k - d),
        "cardinality_lower_bound_on_hints": cardinality_bound,
        "five_group_exact_cover": {
            "exists": five_cover is not None,
            "witness": five_cover,
            "complete_negative_search": five_cover is None,
            "nodes": len(trace),
            "nodes_by_depth": dict(sorted(Counter(node["depth"] for node in trace).items())),
            "trace": trace,
        },
        "short_combinatorial_certificate": {
            "canonical_first_group": canonical,
            "second_pivot": vertices[second_pivot],
            "exhaustive_cases": hand_cases,
        },
        "six_color_witness": {
            "rule": "sum(coordinates) mod 6",
            "groups_by_vertex_index": color_classes,
            "sizes": [len(group) for group in color_classes],
            "partition_and_distance_checks": True,
            "gf2_recovery_equations_checked": equations,
            "nonzero_hint_updates_per_data_flip": 1,
        },
        "chromatic_lower_bound": lower,
        "chromatic_upper_bound": upper,
        "chromatic_number": lower if lower == upper else None,
        "prior_art": [
            "https://aeb.win.tue.nl/drg/graphs/Johnson.html",
            "https://neilsloane.com/doc/Me153.pdf",
            "https://webee.technion.ac.il/people/zivby/papers/indexing/indexing.full.pdf",
        ],
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, help="write the complete compact JSON result")
    args = parser.parse_args()
    result = check()
    serialized = json.dumps(result, ensure_ascii=False, separators=(",", ":")) + "\n"
    if args.output is not None:
        args.output.write_text(serialized, encoding="utf-8")
    print(serialized, end="")


if __name__ == "__main__":
    main()
