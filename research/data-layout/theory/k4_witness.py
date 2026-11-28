#!/usr/bin/env python3
"""Finite K4 endpoint-placement witness using established matching ideas.

Enumeration is independent of MILP synthesis and its action-successor generator.
"""

import argparse
from collections import Counter
from hashlib import sha256
from itertools import combinations, product
import json
from pathlib import Path
import platform

from origin_solver import verify_witness

# Exact key ID = 2 * residue + home. Each residue's two edges partition vertices.
EDGES = ((0, 1), (2, 3), (0, 2), (1, 3), (0, 3), (1, 2))


def construct():
    selected = set()
    considered = 0
    injective = 0
    star_excluded = 0
    logical_keysets = set()
    for count in range(5):
        for keys in combinations(range(6), count):
            degree = [0] * 4
            for key in keys:
                for vertex in EDGES[key]:
                    degree[vertex] += 1
            center = degree.index(3) if count == 3 and 3 in degree else None
            for destinations in product(*(EDGES[key] for key in keys)):
                considered += 1
                if len(set(destinations)) != count:
                    continue
                injective += 1
                if center is not None and center in destinations:
                    star_excluded += 1
                    continue
                state = [-1] * 4
                for key, vertex in zip(keys, destinations):
                    state[vertex] = key
                selected.add(tuple(state))
                logical_keysets.add(keys)
    selected = sorted(selected)
    verification = verify_witness(4, 3, 1, selected)
    source = Path(__file__)
    return {
        "format_version": 1,
        "model": {
            "slots": 4,
            "residues": 3,
            "max_existing_record_relocations": 1,
            "explicit_origin_state_bits": 0,
            "key_encoding": "2 * residue + home; home in {0,1}; empty=-1",
            "payloads": "opaque; surviving exact key identities must remain associated",
        },
        "construction": "fixed K4 endpoint placement; three-edge star center stays empty",
        "novelty": "known matching/two-choice mechanism; no literature novelty claim",
        "scope": "finite six-key universe only; no arbitrary-residue claim",
        "source_sha256": sha256(source.read_bytes()).hexdigest(),
        "checker_source_sha256": sha256(source.with_name("origin_solver.py").read_bytes()).hexdigest(),
        "runtime": {"python": platform.python_version()},
        "counts": {
            "endpoint_assignments_considered": considered,
            "injective_assignments": injective,
            "bad_star_layouts_excluded": star_excluded,
            "logical_keysets": len(logical_keysets),
            "selected_states": len(selected),
            "selected_by_live_count": dict(sorted(Counter(sum(key != -1 for key in s) for s in selected).items())),
        },
        "classification": "finite_feasible_witness_verified",
        "verification": verification,
        "selected_states": [list(state) for state in selected],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = construct()
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(result, separators=(",", ":")) + "\n")
    summary = {key: value for key, value in result.items() if key != "selected_states"}
    if args.output:
        summary["result_file"] = str(args.output)
    else:
        summary["selected_states"] = result["selected_states"]
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
