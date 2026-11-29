#!/usr/bin/env python3
"""Bounded reads-from controls, not a complete C++ or Rust memory-model checker.

The model fixes one writer's store order and enumerates two collections. It
enforces per-cell read-read coherence and exactly the imported writer prefixes
provided by selected release/acquire edges. Distinct version words are required.
No wall-clock response events, compilers, reclamation or dynamic topology are
modeled. The proof in theory/INDEPENDENT_REVIEW.md is the parameterized result.
"""

from __future__ import annotations

import argparse
import itertools
import json
from pathlib import Path


def decode(words: list[tuple[int, int, int, int]]) -> int:
    maximum = max(w[2] for w in words)
    result = 0
    residual = 0
    sealed = False
    for base, delta, generation, seal in words:
        result ^= base ^ delta
        if generation == maximum:
            residual ^= delta
            sealed |= bool(seal)
    return result ^ (0 if sealed else residual)


def allowed_sources(stores: list[dict], versions: list[list[tuple]], choices: tuple, mode: str) -> bool:
    cells = len(versions)
    frontier = 0
    last_per_cell = [0] * cells
    for read_index, (rank, _) in enumerate(choices):
        cell = read_index % cells
        if read_index == cells and mode == "release_fence":
            frontier = max(r for r, _ in choices[:cells])
        floor = max(r for r, _ in versions[cell] if r <= frontier)
        if rank < floor or rank < last_per_cell[cell]:
            return False
        last_per_cell[cell] = rank
        if read_index < cells and mode in ("release_acquire", "seal_only"):
            if rank and (mode == "release_acquire" or stores[rank - 1]["seal"]):
                frontier = max(frontier, rank)
    return True


def check_trace(stores: list[dict], cells: int, mode: str) -> dict:
    """Enumerate RF choices and apply stated coherence necessary conditions."""
    versions = [[(0, (0, 0, 0, 0))] for _ in range(cells)]
    for rank, store in enumerate(stores, 1):
        versions[store["cell"]].append((rank, tuple(store["word"])))
    for values in versions:
        assert len({word for _, word in values}) == len(values), "no ABA required"

    total = allowed = accepted = impossible = 0
    witness = None
    for choices in itertools.product(*(versions + versions)):
        total += 1
        if not allowed_sources(stores, versions, choices, mode):
            continue
        allowed += 1
        if choices[:cells] != choices[cells:]:
            continue
        accepted += 1
        prefix = max(r for r, _ in choices[:cells])
        coherent = [max((x for x in v if x[0] <= prefix), key=lambda x: x[0]) for v in versions]
        if list(choices[:cells]) != coherent:
            impossible += 1
            words = [w for _, w in choices[:cells]]
            if witness is None:
                witness = {"reads_from": [r for r, _ in choices], "first_words": words,
                           "prefix": prefix, "decoder": decode(words)}
    return {"enumerated": total, "allowed_by_restricted_model": allowed,
            "accepted_equal_collects": accepted, "nonprefix_accepts": impossible,
            "first_nonprefix_witness": witness}


def seal_only_counterexample() -> dict:
    # n=5 (hidden root plus five visible vertices); visible v1 has e0,e3,e4.
    # Only e0/e3 change: v4<-1 completes, then v4<-0 installs e0 only.
    stores = [
        {"cell": 0, "word": [0, 1, 1, 0], "seal": False},
        {"cell": 1, "word": [0, 1, 1, 1], "seal": True},
        {"cell": 0, "word": [1, 1, 2, 0], "seal": False},
    ]
    words = [(1, 1, 2, 0), (0, 0, 0, 0), (0, 0, 0, 0)]
    assert decode(words) == 1
    versions = [[(0, (0, 0, 0, 0))] for _ in range(3)]
    for rank, store in enumerate(stores, 1):
        versions[store["cell"]].append((rank, tuple(store["word"])))
    first = ((3, words[0]), (0, words[1]), (0, words[2]))
    choices = first + first
    weak_allowed = allowed_sources(stores, versions, choices, "seal_only")
    strong_rejected = not allowed_sources(stores, versions, choices, "release_acquire")
    assert weak_allowed and strong_rejected
    # Reading e0 at rank 3 synchronizes only in all-release variants.
    # That imports the rank-2 e3 write before validation, excluding rank 0.
    return {"stores": stores, "reads_from": [3, 0, 0, 3, 0, 0],
            "decoded": 1, "logical_v1_at_every_prefix": 0,
            "allowed_seal_only": weak_allowed, "rejected_all_release": strong_rejected}


def line_objective_control() -> dict:
    # Valid six-leaf group on the parent tree: leaves 4..9, each sibling
    # pair has equal deltas, so the three root cuts have p=q0=0.
    # Four delta-1 leaves share line A; delta-2 leaves occupy B,C.
    # Group cell is in D. Lines contain enough padding to make this exact.
    odd = [1, 1, 1, 1, 2, 2]
    line = ["A", "A", "A", "A", "B", "C"]
    candidates = []
    alpha, omega = 1, 3
    for epsilon in (1, 2, 3):
        support = [i for i, q in enumerate(odd) if q ^ epsilon]
        touched = {line[i] for i in support} | {"D"}
        count = len(support) + 1
        cost = alpha * count + omega * len(touched)
        candidates.append({"epsilon": epsilon, "stores": count,
                           "lines": len(touched), "fixed_weight_cost": cost})
    assert candidates[0]["stores"] < candidates[1]["stores"]
    assert candidates[0]["lines"] > candidates[1]["lines"]
    assert candidates[0]["fixed_weight_cost"] > candidates[1]["fixed_weight_cost"]

    # Exhaustive abstract coefficient/partition controls; they test the
    # exact objective identity, not realizability by every tree instance.
    cases = 0
    for values in itertools.product(range(4), repeat=4):
        for p in itertools.product((0, 1), repeat=4):
            for groups in ((0, 0, 1, 1), (0, 1, 2, 3), (0, 0, 0, 0)):
                base_support = sum(bool(v) for v, odd_bit in zip(values, p) if not odd_bit) + sum(p)
                variable_lines = set(groups[i] for i in range(4) if p[i] or values[i])
                base = alpha * (1 + base_support) + omega * (1 + len(variable_lines))
                for epsilon in (1, 2, 3):
                    actual = [v ^ (epsilon if bit else 0) for v, bit in zip(values, p)]
                    actual_lines = {groups[i] for i, v in enumerate(actual) if v}
                    direct = alpha * (1 + sum(bool(v) for v in actual)) + omega * (1 + len(actual_lines))
                    freq = sum(bit and v == epsilon for v, bit in zip(values, p))
                    saved = 0
                    for g in variable_lines:
                        indexes = [i for i in range(4) if groups[i] == g]
                        odd_indexes = [i for i in indexes if p[i]]
                        fixed_zero = all(p[i] or values[i] == 0 for i in indexes)
                        if odd_indexes and fixed_zero and all(values[i] == epsilon for i in odd_indexes):
                            saved += 1
                    assert direct == base - alpha * freq - omega * saved
                    cases += 1
    return {"valid_group_example": candidates, "alpha": alpha, "omega": omega,
            "exact_objective_identity_checks": cases,
            "fixed_line_weights_are_not_a_cpu_performance_claim": True}


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    traces = {
        "seal_only_witness": seal_only_counterexample()["stores"],
        "three_replacements": [
            {"cell": 0, "word": [0, 1, 1, 0], "seal": False},
            {"cell": 1, "word": [0, 1, 1, 1], "seal": True},
            {"cell": 0, "word": [1, 1, 2, 0], "seal": False},
            {"cell": 1, "word": [1, 1, 2, 1], "seal": True},
            {"cell": 0, "word": [0, 2, 3, 0], "seal": False},
            {"cell": 1, "word": [0, 2, 3, 1], "seal": True},
        ],
        "three_cells": [
            {"cell": 0, "word": [0, 1, 1, 0], "seal": False},
            {"cell": 1, "word": [0, 1, 1, 0], "seal": False},
            {"cell": 2, "word": [0, 1, 1, 1], "seal": True},
            {"cell": 1, "word": [1, 2, 2, 0], "seal": False},
            {"cell": 0, "word": [1, 2, 2, 1], "seal": True},
            {"cell": 2, "word": [1, 3, 3, 0], "seal": False},
            {"cell": 0, "word": [3, 3, 3, 1], "seal": True},
        ],
    }
    results = {}
    for name, stores in traces.items():
        count = max(s["cell"] for s in stores) + 1
        results[name] = {}
        for mode in ("release_acquire", "release_fence", "seal_only", "relaxed"):
            result = check_trace(stores, count, mode)
            results[name][mode] = result
            if mode in ("release_acquire", "release_fence"):
                assert result["nonprefix_accepts"] == 0
    assert results["seal_only_witness"]["seal_only"]["nonprefix_accepts"] > 0
    output = {"scope": "Restricted reads-from model; not full Rust/C++ validation or hardware evidence",
              "traces": results, "negative_control": seal_only_counterexample(),
              "line_objective": line_objective_control()}
    encoded = json.dumps(output, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded)
    else:
        print(encoded, end="")


if __name__ == "__main__":
    main()
