#!/usr/bin/env python3
"""Exact-target oracle for nonsaturated grow and named native-token retag.

This deliberately reuses the independently written exact permutation oracle
from verify_exact_layout.py. It does not import or reproduce Rust's finder.
"""
from __future__ import annotations

import argparse
from collections import Counter
from hashlib import sha256
from itertools import product
import json
from pathlib import Path

from verify_exact_layout import Token, exact_targets, old_tokens, token


def minimum(targets, capacities):
    feasible = [target for target in targets
                if all(count <= cap for count, cap in zip(target.counts, capacities))]
    return min((target.moves for target in feasible), default=-1), len(feasible)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--vectors", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    rows = ["q\tn\toperation\tanchor\tkind\told_masks\told_capacities\texpected_old_moves\n"]
    reports = []
    max_examples = {}

    def emit(q, masks, capacities, operation, anchor, kind, optimum, count, stats):
        stats[operation+"_requests"] += 1
        stats[operation+("_admitted" if optimum >= 0 else "_infeasible")] += 1
        stats[operation+"_exact_feasible_targets"] += count
        if optimum >= 0:
            stats[operation+"_max_old_moves"] = max(stats[operation+"_max_old_moves"], optimum)
            key = operation+"_q"+str(q)
            if key not in max_examples or optimum > max_examples[key]["minimum_old_moves"]:
                max_examples[key] = {"q": q, "masks": masks, "capacities": capacities,
                    "anchor": anchor, "kind": kind, "minimum_old_moves": optimum}
        rows.append("\t".join(map(str, (q, len(masks), operation, anchor, kind,
            ",".join(map(str, masks)), ",".join(map(str, capacities)), optimum)))+"\n")

    for q, n in [(2, n) for n in range(1, 4)] + [(3, n) for n in range(1, 3)]:
        stats = Counter()
        for masks in product(range(1 << q), repeat=n):
            old = old_tokens(masks, q)
            occupied = tuple(mask.bit_count() for mask in masks)
            insert_targets = [exact_targets(old + (token(n*q, kind, None),), q, n)
                              for kind in range(q)]
            retag_targets = []
            for index, named in enumerate(old):
                for kind in range(q):
                    changed = Token(named.number, kind, named.key, named.payload, named.old_home)
                    assert changed.key == named.key and changed.payload is named.payload
                    updated = old[:index] + (changed,) + old[index+1:]
                    retag_targets.append((named.number, kind, exact_targets(updated, q, n)))
            for capacities in product(*(range(count, q+1) for count in occupied)):
                if capacities != occupied:
                    for anchor, capacity in enumerate(capacities):
                        if capacity < q:
                            final_caps = list(capacities)
                            final_caps[anchor] += 1
                            for kind, targets in enumerate(insert_targets):
                                optimum, count = minimum(targets, final_caps)
                                emit(q, masks, capacities, "grow", anchor, kind,
                                     optimum, count, stats)
                for identifier, kind, targets in retag_targets:
                    optimum, count = minimum(targets, capacities)
                    emit(q, masks, capacities, "retag", identifier, kind,
                         optimum, count, stats)
        reports.append({"q": q, "n": n, **stats})

    vector_data = "".join(rows).encode()
    args.vectors.write_bytes(vector_data)
    source = Path(__file__)
    receipt = {"status": "oracle_generated", "total_requests": len(rows)-1,
        "reports": reports, "maximum_movement_examples": max_examples,
        "method": "every distinct-token target injection; no path finder imported",
        "retag_schema": "anchor is exact old token ID i*q+t; kind is requested new type",
        "native_identity": "retag changes class only; key bytes, payload object and old home retained",
        "vectors": {"filename": args.vectors.name, "bytes": len(vector_data),
                    "sha256": sha256(vector_data).hexdigest()},
        "source_sha256": sha256(source.read_bytes()).hexdigest(),
        "shared_exact_oracle_sha256": sha256((source.parent/"verify_exact_layout.py").read_bytes()).hexdigest(),
        "limits": ["oracle_generation alone does not validate the Rust implementation",
                   "finite exact endpoint optima, not a proof for arbitrary parameters",
                   "old movement counts include the named retag token if its block changes"]}
    args.out.write_text(json.dumps(receipt, indent=2)+"\n")
    print(json.dumps({"status": receipt["status"], "requests": len(rows)-1,
                      "vectors_sha256": receipt["vectors"]["sha256"]}))


if __name__ == "__main__":
    main()
