#!/usr/bin/env python3
"""Small coherent-state control for owner-selected local-seal planes.

This is not a Rust multiwriter implementation, an SC reader-history explorer,
or a test of changing ownership. It checks the proposed fixed-domain algebra
after each store in every order-preserving merge of two finite writer traces.

The n=6 tree is the explicit small instance of the reviewed arithmetic tree:
root 0; visible vertices 1..5; edges (0,1),(0,2),(0,3),(1,4),(1,5).
Only that tree instance and the published word fields are shared with Rust.
Initialization routes each initial scalar along its root path; the decoder
computes max, residual and seal directly, rather than copying Summary::combine.
The oracle is an independent ordinary visible array changed only at each
declared writer commit. No new source or experiment is executed on import.
"""

from __future__ import annotations

import argparse
import hashlib
import itertools
import json
from pathlib import Path
import sys
import time


EDGES = ((0, 1), (0, 2), (0, 3), (1, 4), (1, 5))
INITIAL = (1, 2, 4, 8, 16)
COLORS = 2
ZERO = (0, 0, 0, False)
EXPECTED_SEAL_SHA256 = "70201b655c278f30e9299461708bb2dc2a71a96efbc278d39ffe707cb623f1da"
PARENT_EDGE = {child: (parent, edge) for edge, (parent, child) in enumerate(EDGES)}
INCIDENT = {
    vertex: tuple(edge for edge, ends in enumerate(EDGES) if vertex in ends)
    for vertex in range(1, 6)
}


def root_path(vertex):
    result = []
    while vertex:
        vertex, edge = PARENT_EDGE[vertex]
        result.append(edge)
    return tuple(result)


PATHS = {vertex: root_path(vertex) for vertex in range(1, 6)}
DESCENDANTS = {
    edge: tuple(vertex for vertex in range(1, 6) if edge in PATHS[vertex])
    for edge in range(len(EDGES))
}


def xor_all(values):
    result = 0
    for value in values:
        result ^= value
    return result


def encode(owners):
    planes = [[0] * len(EDGES) for _ in range(COLORS)]
    for vertex, value in enumerate(INITIAL, 1):
        color = owners[vertex - 1]
        for edge in PATHS[vertex]:
            planes[color][edge] ^= value
    return [[(value, 0, 0, False) for value in plane] for plane in planes]


def decode(words):
    """Independent setwise implementation of the proved coherent-row formula."""
    maximum = max((word[2] for word in words), default=0)
    projected = xor_all(word[0] ^ word[1] for word in words)
    residual = xor_all(word[1] for word in words if word[2] == maximum)
    has_seal = any(word[3] for word in words if word[2] == maximum)
    return projected if has_seal else projected ^ residual


def writer_actions(color, target, next_value):
    path = PATHS[target]
    delta = INITIAL[target - 1] ^ next_value
    assert delta != 0
    # The first path edge is incident to the target: hold it until commit.
    ordered = path[1:] + path[:1]
    return tuple(
        (color, edge, edge == path[0], target, next_value, delta)
        for edge in ordered
    )


def merges(left, right):
    """Enumerate every merge while preserving each writer's program order."""
    total = len(left) + len(right)
    for left_positions in itertools.combinations(range(total), len(left)):
        use_left = set(left_positions)
        a = b = 0
        result = []
        for position in range(total):
            if position in use_left:
                result.append(left[a])
                a += 1
            else:
                result.append(right[b])
                b += 1
        yield tuple(result)


class BudgetExceeded(Exception):
    pass


class CheckFailure(Exception):
    def __init__(self, kind, details):
        self.kind = kind
        self.details = details


def require(condition, kind, **details):
    if not condition:
        raise CheckFailure(kind, details)


def run(args):
    started = time.monotonic()
    source = Path(args.seal_source)
    source_sha = hashlib.sha256(source.read_bytes()).hexdigest()
    script_sha = hashlib.sha256(Path(__file__).read_bytes()).hexdigest()
    report = {
        "schema": 1,
        "scope": "fixed n6, two fixed owner planes, two single visible replacements; coherent images only",
        "source_binding": {
            "seal_source": "prototype/src/seal.rs",
            "seal_sha256": source_sha,
            "expected_seal_sha256": args.expected_seal_sha256,
            "checker_sha256": script_sha,
            "tree_provenance": "explicit n6 instance of the reviewed arithmetic tree",
            "encoder": "route each owned initial visible scalar along its root path",
            "decoder": "independent direct max/residual/seal computation",
            "oracle": "ordinary visible array updated at declared commit stores",
        },
        "limits": {"seconds": args.seconds, "max_images": args.max_images},
        "model": {
            "encoded_vertices": 6,
            "visible_vertices": 5,
            "colors": COLORS,
            "initial_visible": INITIAL,
            "dense_slots": COLORS * len(EDGES),
            "subtree_visible_sizes": [len(DESCENDANTS[e]) for e in range(len(EDGES))],
            "sparse_slot_bound": sum(min(COLORS, len(v)) for v in DESCENDANTS.values()),
            "slot_counts_exclude_address_metadata": True,
            "replacement_value_families": ["old^0x55, old^0xaa", "0, old^0x8000"],
            "generations_per_plane": 1,
            "reader_interleavings": False,
            "native_values": False,
            "dynamic_owner_or_slot_changes": False,
        },
        "counts": {
            "owner_assignments": 0,
            "target_pairs": 0,
            "value_families": 2,
            "cases": 0,
            "overlapping_path_cases": 0,
            "interleavings": 0,
            "coherent_images": 0,
            "owner_point_checks": 0,
            "foreign_zero_checks": 0,
            "sparse_equivalence_checks": 0,
            "permanent_absence_cell_checks": 0,
        },
    }
    counts = report["counts"]
    sparse_histogram = {}
    image_digest = hashlib.sha256()
    context = {}

    def check_image(planes, oracle, owners, needed):
        if counts["coherent_images"] >= args.max_images:
            raise BudgetExceeded("coherent image count")
        if time.monotonic() - started > args.seconds:
            raise BudgetExceeded("wall-time budget")
        counts["coherent_images"] += 1
        for vertex in range(1, 6):
            owner = owners[vertex - 1]
            row = INCIDENT[vertex]
            own_value = decode([planes[owner][edge] for edge in row])
            require(own_value == oracle[vertex - 1], "owner_decode", vertex=vertex,
                    actual=own_value, expected=oracle[vertex - 1])
            counts["owner_point_checks"] += 1
            foreign = 1 - owner
            foreign_value = decode([planes[foreign][edge] for edge in row])
            require(foreign_value == 0, "foreign_contribution", vertex=vertex,
                    color=foreign, actual=foreign_value)
            counts["foreign_zero_checks"] += 1
            sparse_words = [planes[owner][edge] if (edge, owner) in needed else ZERO
                            for edge in row]
            require(decode(sparse_words) == own_value, "sparse_decode", vertex=vertex)
            counts["sparse_equivalence_checks"] += 1
        for color in range(COLORS):
            for edge in range(len(EDGES)):
                if (edge, color) not in needed:
                    require(planes[color][edge] == ZERO, "absent_cell_changed",
                            color=color, edge=edge, word=planes[color][edge])
                    counts["permanent_absence_cell_checks"] += 1
        image_digest.update(json.dumps(
            [context, planes, oracle], sort_keys=True, separators=(",", ":")
        ).encode())

    try:
        require(source_sha == args.expected_seal_sha256, "source_hash_mismatch",
                actual=source_sha, expected=args.expected_seal_sha256)
        for owner_mask in range(1, (1 << len(INITIAL)) - 1):
            owners = tuple((owner_mask >> index) & 1 for index in range(len(INITIAL)))
            domains = [tuple(v for v in range(1, 6) if owners[v - 1] == color)
                       for color in range(COLORS)]
            needed = {(edge, owners[v - 1]) for v in range(1, 6) for edge in PATHS[v]}
            subtree_count = sum(len({owners[v - 1] for v in descendants})
                                for descendants in DESCENDANTS.values())
            bound = sum(min(COLORS, len(descendants)) for descendants in DESCENDANTS.values())
            require(len(needed) == subtree_count <= bound, "sparse_slot_formula",
                    slots=len(needed), subtree_count=subtree_count, bound=bound)
            sparse_histogram[subtree_count] = sparse_histogram.get(subtree_count, 0) + 1
            counts["owner_assignments"] += 1
            for a, b in itertools.product(*domains):
                counts["target_pairs"] += 1
                # Two distinct nonzero deltas; second family includes visible absence.
                values = ((INITIAL[a - 1] ^ 0x55, INITIAL[b - 1] ^ 0xAA),
                          (0, INITIAL[b - 1] ^ 0x8000))
                for family, (new_a, new_b) in enumerate(values):
                    left = writer_actions(0, a, new_a)
                    right = writer_actions(1, b, new_b)
                    counts["cases"] += 1
                    if set(PATHS[a]) & set(PATHS[b]):
                        counts["overlapping_path_cases"] += 1
                    for schedule in merges(left, right):
                        counts["interleavings"] += 1
                        planes = encode(owners)
                        oracle = list(INITIAL)
                        context = {"owners": owners, "targets": (a, b), "family": family,
                                   "next_values": (new_a, new_b),
                                   "schedule": [(x[0], x[1], x[2]) for x in schedule],
                                   "prefix": 0}
                        check_image(planes, oracle, owners, needed)
                        for position, action in enumerate(schedule, 1):
                            color, edge, commit, target, next_value, delta = action
                            require((edge, color) in needed, "store_to_absent_cell",
                                    color=color, edge=edge)
                            old_base, old_delta, old_generation, old_seal = planes[color][edge]
                            require(old_generation == 0 and not old_seal,
                                    "duplicate_generation_install", color=color, edge=edge)
                            planes[color][edge] = (old_base ^ old_delta, delta, 1, commit)
                            if commit:
                                oracle[target - 1] = next_value
                            context["prefix"] = position
                            check_image(planes, oracle, owners, needed)
        require(counts["overlapping_path_cases"] > 0, "missing_overlap_coverage")
        report["status"] = "passed"
    except BudgetExceeded as error:
        report["status"] = "incomplete_budget"
        report["reason"] = str(error)
        report["context"] = context
    except CheckFailure as error:
        report["status"] = "failed"
        report["failure"] = {"kind": error.kind, **error.details, "context": context}
    report["sparse_slot_histogram"] = sparse_histogram
    report["coherent_image_sha256"] = image_digest.hexdigest()
    report["elapsed_seconds"] = time.monotonic() - started
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seconds", type=float, default=10.0)
    parser.add_argument("--max-images", type=int, default=20_000)
    parser.add_argument("--seal-source", default=str(
        Path(__file__).resolve().parents[1] / "prototype/src/seal.rs"))
    parser.add_argument("--expected-seal-sha256", default=EXPECTED_SEAL_SHA256)
    args = parser.parse_args()
    if args.seconds <= 0 or args.max_images <= 0:
        parser.error("budgets must be positive")
    report = run(args)
    print(json.dumps(report, indent=2, sort_keys=True))
    return 0 if report["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
