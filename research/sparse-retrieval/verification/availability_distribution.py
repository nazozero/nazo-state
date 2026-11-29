#!/usr/bin/env python3
"""Independent finite support-topology check of the exact availability counts."""
from collections import Counter
from fractions import Fraction
import hashlib
import itertools as it
import json
from math import comb
from pathlib import Path


def smallest_component(target, forbidden_edges):
    choices = []
    for seed in target:
        component = {seed}
        changed = True
        while changed:
            changed = False
            for u, v in forbidden_edges:
                if (u in component) != (v in component):
                    component.update([u, v])
                    changed = True
        internal_edges = sum(u in component and v in component for u, v in forbidden_edges)
        if internal_edges >= len(component):
            # With two forbidden coordinates this is exactly a parallel pair;
            # distinct gains force its two potentials to zero.
            continue
        choices.append(len(component))
    assert choices
    return min(choices)


def main():
    result = []
    stream = hashlib.sha256()
    total = 0
    for h in range(3, 9):
        edges = [(u, v) for v in range(1, h) for u in range(v) for _ in range(2)]
        target = edges[0]
        counts = Counter()
        for forbidden in it.combinations(range(1, len(edges)), 2):
            m = smallest_component(target, [edges[i] for i in forbidden])
            assert 1 <= m <= 3
            counts[m] += 1
            stream.update(json.dumps([h, forbidden, m]).encode() + b"\n")
            total += 1
        d = comb(len(edges) - 1, 2)
        n3 = 8 * (h - 2)
        n2 = 5 * (h - 2) * (h - 3)
        assert counts[1] == d - n2 - n3 and counts[2] == n2 and counts[3] == n3
        observed = Fraction(sum(counts[m] * m * (2 * h - m - 1) for m in [1, 2, 3]), d)
        formula = Fraction(2 * h - 2) + Fraction((2 * h - 4) * n2 + (4 * h - 10) * n3, d)
        assert observed == formula
        result.append({"H": h, "L": len(edges), "forbidden_pairs": d,
                       "counts_by_m": {str(m): counts[m] for m in [1, 2, 3]},
                       "mean_local_probes": str(observed), "also_globally_optimal": h != 4})
    assert total == 2947
    receipt = {"status": "passed", "fixed_target": [0, 1, 0], "cases": total, "families": result,
               "method": "independent forbidden-support connected components; no field or candidate imports",
               "scope": "uniformly enumerated two-coordinate unavailability; no workload or latency inference",
               "stream_sha256": stream.hexdigest(),
               "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
               "Rust_full_batch_repeated": False}
    Path(__file__).with_name("availability-distribution.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"status": "passed", "cases": total, "families": len(result)}))


if __name__ == "__main__":
    main()
