#!/usr/bin/env python3
"""All-target same-L bipartite comparator; no inherited cut implementation."""
import argparse
from collections import Counter
import hashlib
from itertools import combinations
import json
from pathlib import Path
import subprocess
from verify_component_costs import catalog, columns, frozen_certificate, optimum


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    lines, expected, profiles, witnesses = [], [], [], []
    checks = basis = 0
    for t in [3, 4, 5]:
        n = 2 * t - 1
        edges = [(u, t + v) for u in range(t) for v in range(t - 1)]
        cols = columns(n, edges, None)
        candidates = catalog(n, cols)
        by_f = {f: [] for f in range(3)}
        for target in range(len(edges)):
            others = [i for i in range(len(edges)) if i != target]
            for f in range(3):
                for forbidden in combinations(others, f):
                    result = optimum(candidates, target, sum(1 << i for i in forbidden))
                    assert result is not None
                    cost, q, boundary = result
                    raw = boundary ^ (1 << target)
                    for i, col in enumerate(cols):
                        assert (((q & col).bit_count() % 2) ^ ((raw >> i) & 1)) == (i == target)
                        basis += 1
                    checks += 1
                    by_f[f].append(cost)
                    if target == 0 and cost == [t - 1, t, 2 * t - 2][f] and not any(
                            w["t"] == t and len(w["forbidden"]) == f for w in witnesses):
                        cert = frozen_certificate(n, edges, None, cols, target, forbidden, q, boundary, cost)
                        cert["t"] = t
                        witnesses.append(cert)
                    allowed = [i for i in others if i not in forbidden]
                    lines.append("|".join([str(n), str(cols[target]), ",".join(["1"] * n),
                        ",".join(str(cols[i]) for i in forbidden),
                        ",".join(f"{cols[i]}:1" for i in allowed)]))
                    expected.append(cost)
        assert [max(by_f[f]) for f in range(3)] == [t - 1, t, 2 * t - 2]
        profiles.append({"t": t, "hints": n, "raws": len(edges),
            "profile": [{"forbidden_count": f, "cases": len(values),
                "worst": max(values), "histogram": dict(sorted(Counter(values).items()))}
                for f, values in by_f.items()]})
    data = "\n".join(lines) + "\n"
    rust = None
    if args.binary:
        run = subprocess.run([str(args.binary.resolve())], input=data, text=True,
                             capture_output=True, check=True)
        outputs = run.stdout.splitlines()
        assert len(outputs) == len(expected)
        assert all(line != "none" and int(line.split(",")[0]) == value
                   for line, value in zip(outputs, expected))
        rust = {"cases": len(outputs), "output_sha256": hashlib.sha256(run.stdout.encode()).hexdigest()}
    root = Path(__file__).parent
    receipt = {"status": "passed", "cases": checks, "basis_coefficients": basis,
        "profiles": profiles, "witnesses": witnesses, "rust_evaluator": rust,
        "input_sha256": hashlib.sha256(data.encode()).hexdigest(),
        "source_sha256": {p: hashlib.sha256((root / p).read_bytes()).hexdigest()
                           for p in ["verify_bipartite.py", "verify_component_costs.py"]},
        "protected_search_executed": False, "engine_performance_claim": False}
    args.output.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"status": "passed", "cases": checks,
                      "basis_coefficients": basis, "profiles": profiles}))


if __name__ == "__main__":
    main()
