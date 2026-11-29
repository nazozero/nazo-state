#!/usr/bin/env python3
"""Fixed two-separator family, exact q oracle, and basis recoding certificates."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import subprocess

from verify_component_costs import catalog, columns, frozen_certificate, optimum


def family(p, r):
    width = 1 + p + 2 * r
    edges, tags = [], []
    for side in range(2):
        hub = 2 + side * width
        part = [(0, hub), (1, hub)]
        for i in range(p):
            leaf = hub + 1 + i
            part += [(0, leaf), (leaf, hub)]
        for i in range(r):
            a = hub + 1 + p + 2 * i
            b = a + 1
            part += [(hub, a), (a, b), (b, hub)]
        edges += part
        tags += [side] * len(part)
    interior = list(range(2 + width, 2 + 2 * width))
    switched = [tuple((1 - v if v < 2 and side else v) for v in edge)
                for edge, side in zip(edges, tags)]
    return 2 + 2 * width, edges, switched, interior


def encoded_basis(cols, coordinate):
    return cols[coordinate]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    lines, expected, profiles, witnesses = [], [], [], []
    checks = basis_checks = commute_checks = 0
    for p, r in [(1, 1), (2, 1)]:
        n, before, after, interior = family(p, r)
        assert n == 4 + 2 * p + 4 * r
        assert len(before) == 4 * p + 4 + 6 * r
        old_cols, new_cols = columns(n, before, None), columns(n, after, None)
        interior_mask = sum(1 << v for v in interior)
        boundary = [i for i, edge in enumerate(before)
                    if sum(v in interior for v in edge) == 1]
        assert len(boundary) == p + 2

        def flip(hints):
            z = (hints & interior_mask).bit_count() % 2
            return hints ^ (3 if z else 0)

        # A complete linear-basis check proves all raw bit inputs, without
        # treating a few randomly selected raw vectors as exhaustive evidence.
        for i in range(len(before)):
            old, new = encoded_basis(old_cols, i), encoded_basis(new_cols, i)
            assert flip(old) == new and flip(new) == old
            assert ((old & interior_mask).bit_count() % 2) == (i in boundary)
            basis_checks += 1
        for x in [0, *old_cols]:
            for old_delta, new_delta in zip(old_cols, new_cols):
                assert flip(x ^ old_delta) == flip(x) ^ new_delta
                commute_checks += 1

        for switched, edges, cols in [(False, before, old_cols), (True, after, new_cols)]:
            candidates = catalog(n, cols)
            by_f = {0: [], 1: []}
            for target in range(len(edges)):
                for forbidden in [(), *[(i,) for i in range(len(edges)) if i != target]]:
                    mask = sum(1 << i for i in forbidden)
                    result = optimum(candidates, target, mask)
                    assert result is not None
                    cost, q, boundary_q = result
                    raw_support = boundary_q ^ (1 << target)
                    # Explicit cancellation on every raw coordinate.
                    for i, col in enumerate(cols):
                        coefficient = (q & col).bit_count() % 2
                        coefficient ^= (raw_support >> i) & 1
                        assert coefficient == (i == target)
                    by_f[len(forbidden)].append(cost)
                    checks += 1
                    if target == 0 and not forbidden:
                        cert = frozen_certificate(n, edges, None, cols, target, forbidden, q, boundary_q, cost)
                        cert.update({"p": p, "r": r, "orientation": int(switched),
                            "switched_interior": interior, "switch_z_hint_reads": len(interior),
                            "switch_terminal_hint_reads": 2, "switch_total_hint_reads": len(interior) + 2,
                            "switch_hint_writes": 2, "switch_orientation_bit_writes": 1,
                            "switch_orientation_bit_reads": 1,
                            "switch_raw_boundary": boundary})
                        witnesses.append(cert)
                    allowed = [i for i in range(len(edges)) if i != target and i not in forbidden]
                    lines.append("|".join([str(n), str(cols[target]), ",".join(["1"] * n),
                        ",".join(str(cols[i]) for i in forbidden),
                        ",".join(f"{cols[i]}:1" for i in allowed)]))
                    expected.append(cost)
            claimed = p + 2 if switched else p + 2 + min(p, 2 * r)
            assert max(by_f[0]) == claimed
            profiles.append({"p": p, "r": r, "n": n, "m": len(edges),
                "orientation": int(switched), "max_hint_update_support": max(c.bit_count() for c in cols),
                "queries": [{"forbidden_count": f, "cases": len(values),
                    "worst": max(values), "sum_optima": sum(values),
                    "histogram": dict(sorted(Counter(values).items()))}
                    for f, values in by_f.items()]})

    data = "\n".join(lines) + "\n"
    rust = None
    if args.binary:
        run = subprocess.run([str(args.binary.resolve())], input=data, text=True,
                             capture_output=True, check=True)
        outputs = run.stdout.splitlines()
        assert len(outputs) == len(expected)
        for value, line in zip(expected, outputs):
            assert line != "none" and int(line.split(",")[0]) == value
        rust = {"cases": len(outputs), "output_sha256": hashlib.sha256(run.stdout.encode()).hexdigest()}
    root = Path(__file__).parent
    receipt = {"status": "passed", "q_enumeration_cases": checks,
        "recoding_basis_cases": basis_checks, "update_recoding_commutation_cases": commute_checks,
        "profiles": profiles, "witnesses": witnesses, "rust_evaluator": rust,
        "input_sha256": hashlib.sha256(data.encode()).hexdigest(),
        "source_sha256": {p: hashlib.sha256((root / p).read_bytes()).hexdigest()
                           for p in ["verify_whitney_switch.py", "verify_component_costs.py"]},
        "counted_extra_forbidden_profile_not_parameterized_theorem": True,
        "worldwide_originality_claim": False, "engine_performance_claim": False,
        "protected_search_executed": False}
    args.output.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"status": "passed", "q_enumeration_cases": checks,
        "recoding_basis_cases": basis_checks, "update_recoding_commutation_cases": commute_checks,
        "profiles": profiles}))


if __name__ == "__main__":
    main()
