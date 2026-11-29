#!/usr/bin/env python3
"""Independent finite acceptance: exhaustive q support and exact decision trees.

No graph contraction, min-cut implementation, or candidate-generator import.
New encoders can supply JSON cases through --cases. The optional Rust binary
is the frozen parent's graphic decoder, used only as a third comparator.
"""
from __future__ import annotations

import argparse
from collections import Counter
from functools import lru_cache
import hashlib
import itertools
import json
from pathlib import Path
import subprocess


def xor_dot(a, b):
    return (a & b).bit_count() % 2


def normalize(case):
    columns = tuple(case["columns"])
    hints = case["hints"]
    target = case.get("target", 0)
    forbidden = frozenset(case.get("forbidden", []))
    hint_costs = tuple(case.get("hint_costs", [1] * hints))
    raw_costs = tuple(case.get("raw_costs", [1] * len(columns)))
    assert 1 <= hints <= 16
    assert columns and all(0 <= x < (1 << hints) for x in columns)
    assert 0 <= target < len(columns) and target not in forbidden
    assert forbidden <= set(range(len(columns)))
    assert len(hint_costs) == hints and len(raw_costs) == len(columns)
    assert all(isinstance(x, int) and x >= 0 for x in hint_costs + raw_costs)
    allowed = tuple(i for i in range(len(columns)) if i != target and i not in forbidden)
    return columns, hints, target, forbidden, allowed, hint_costs, raw_costs


def q_witness(case):
    columns, hints, target, forbidden, allowed, hc, rc = normalize(case)
    best = None
    for q in range(1 << hints):
        coeff = tuple(xor_dot(q, g) for g in columns)
        if coeff[target] != 1 or any(coeff[i] for i in forbidden):
            continue
        hs = tuple(i for i in range(hints) if q & (1 << i))
        rs = tuple(i for i in allowed if coeff[i])
        cost = sum(hc[i] for i in hs) + sum(rc[i] for i in rs)
        if best is None or (cost, q) < (best["cost"], best["q"]):
            best = {"q": q, "hints": list(hs), "raw": list(rs), "cost": cost}
    return best


def check_witness(case, witness, exhaust_values=True):
    columns, hints, target, forbidden, allowed, hc, rc = normalize(case)
    assert witness is not None
    q = witness["q"]
    assert 0 <= q < (1 << hints)
    hs = [i for i in range(hints) if q & (1 << i)]
    rs = witness["raw"]
    assert witness["hints"] == hs and len(rs) == len(set(rs))
    assert set(rs) <= set(allowed)
    coefficients = [xor_dot(q, g) ^ int(i in rs) for i, g in enumerate(columns)]
    assert coefficients == [int(i == target) for i in range(len(columns))]
    assert witness["cost"] == sum(hc[i] for i in hs) + sum(rc[i] for i in rs)
    states_checked = 0
    if exhaust_values:
        assert len(columns) <= 12, "explicit value enumeration requires a bounded domain"
        for raw in range(1 << len(columns)):
            hint_values = [sum(((g >> h) & 1) * ((raw >> i) & 1)
                               for i, g in enumerate(columns)) % 2 for h in hs]
            answer = (sum(hint_values) + sum((raw >> i) & 1 for i in rs)) % 2
            assert answer == (raw >> target) & 1
            states_checked += 1
    return {"basis_coefficients": coefficients, "raw_states_checked": states_checked}


def exact_truth_tree(cell_tables, target_table, costs, domain=None):
    """All exact deterministic trees over supplied finite cell truth tables.

    This also accepts nonlinear cell tables; its only assumptions are fixed
    finite tables, fixed nonnegative costs, and the explicitly supplied domain.
    It returns minimum WORST-CASE cost, not expected or randomized cost.
    """
    assert len(cell_tables) == len(costs)
    assert all(len(t) == len(target_table) for t in cell_tables)
    assert all(isinstance(c, int) and c >= 0 for c in costs)
    states = tuple(range(len(target_table))) if domain is None else tuple(domain)
    assert states and all(0 <= s < len(target_table) for s in states)
    infinity = sum(costs) + 1

    @lru_cache(None)
    def solve(possible, unread):
        if len({target_table[x] for x in possible}) == 1:
            return 0
        best = infinity
        for cell in unread:
            parts = {}
            for x in possible:
                parts.setdefault(cell_tables[cell][x], []).append(x)
            if len(parts) == 1:
                continue
            remaining = tuple(i for i in unread if i != cell)
            candidate = costs[cell] + max(solve(tuple(part), remaining) for part in parts.values())
            best = min(best, candidate)
        return best

    answer = solve(states, tuple(range(len(cell_tables))))
    return None if answer >= infinity else answer


def tree_optimum(case, domain=None):
    columns, hints, target, forbidden, allowed, hc, rc = normalize(case)
    assert len(columns) <= 8, "explicit adaptive DP budget is at most eight independent raw bits"
    raw_states = range(1 << len(columns))
    tables = [[sum(((g >> h) & 1) * ((x >> i) & 1)
                   for i, g in enumerate(columns)) % 2 for x in raw_states] for h in range(hints)]
    tables.extend([[(x >> i) & 1 for x in raw_states] for i in allowed])
    outputs = [(x >> target) & 1 for x in raw_states]
    return exact_truth_tree(tables, outputs, list(hc) + [rc[i] for i in allowed], domain)


def baseline_cases():
    for h, max_bits in [(1, 3), (2, 3), (3, 2)]:
        options = [g for g in range(1 << h) if g.bit_count() <= 2]
        for bits in range(1, max_bits + 1):
            for target_column in options[1:]:
                for others in itertools.product(options, repeat=bits - 1):
                    columns = [target_column, *others]
                    for f in range(1 << (bits - 1)):
                        forbidden = [i for i in range(1, bits) if f & (1 << (i - 1))]
                        for weighted in [False, True]:
                            yield {"name": f"h{h}-l{bits}-{'weighted' if weighted else 'unit'}",
                                   "hints": h, "columns": columns, "forbidden": forbidden,
                                   "hint_costs": [i % 3 if weighted else 1 for i in range(h)],
                                   "raw_costs": [(i + 1) % 3 if weighted else 1 for i in range(bits)]}


def rust_line(case):
    columns, hints, target, forbidden, allowed, hc, rc = normalize(case)
    if not columns[target] or any(g.bit_count() > 2 for g in columns) or hints > 12:
        return None
    # Zero nontarget forms impose no constraint or cost and are omitted from
    # the frozen executable's stricter nonzero-column interface.
    f = [columns[i] for i in sorted(forbidden) if columns[i]]
    a = [(columns[i], rc[i]) for i in allowed if columns[i]]
    return "|".join([str(hints), str(columns[target]), ",".join(map(str, hc)),
                     ",".join(map(str, f)), ",".join(f"{g}:{c}" for g, c in a)])


def controls():
    zero = {"hints": 1, "columns": [0, 1]}
    blocked = {"hints": 1, "columns": [1, 1], "forbidden": [1]}
    paid = {"hints": 1, "columns": [1, 1], "raw_costs": [1, 4]}
    assert q_witness(zero) is None and tree_optimum(zero) is None
    assert q_witness(blocked) is None and tree_optimum(blocked) is None
    witness = q_witness(paid)
    assert witness["cost"] == 5 == tree_optimum(paid)
    check_witness(paid, witness)
    assert tree_optimum(zero, domain=[0, 3]) == 1
    # Grounded and ungrounded orientations are both represented, including
    # a zero-cost optimum. The certificate itself is independently expanded.
    orient = {"hints": 3, "columns": [3, 5, 6], "forbidden": [1], "hint_costs": [4, 0, 2]}
    chosen = q_witness(orient)
    assert chosen["cost"] == tree_optimum(orient)
    check_witness(orient, chosen)
    # Deliberately corrupted support must not pass the coefficient checker.
    bad = dict(witness, raw=[])
    rejected = False
    try:
        check_witness(paid, bad)
    except AssertionError:
        rejected = True
    assert rejected
    return {"zero_target": "infeasible", "forbidden_parallel": "infeasible",
            "allowed_parallel": witness, "restricted_promise": {"domain": [0, 3], "cost": 1,
            "full_domain_cost": None}, "ungrounded_weighted": chosen,
            "corrupted_support": "rejected"}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--rust", type=Path)
    parser.add_argument("--cases", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    instances = json.loads(args.cases.read_text()) if args.cases else list(baseline_cases())
    assert isinstance(instances, list) and instances
    parent = Path(__file__).resolve().parents[2] / "cross-track-audit"
    rust_answers = {}
    input_lines = [(i, rust_line(case)) for i, case in enumerate(instances)]
    input_lines = [(i, line) for i, line in input_lines if line is not None]
    rust_stdout = ""
    if args.rust:
        proc = subprocess.run([str(args.rust.resolve())], input="\n".join(s for _, s in input_lines) + "\n",
                              text=True, capture_output=True, check=True)
        rust_stdout = proc.stdout
        lines = proc.stdout.splitlines()
        assert len(lines) == len(input_lines)
        rust_answers = dict(zip((i for i, _ in input_lines), lines))
    counts = Counter()
    stream = hashlib.sha256()
    retained = []
    for i, case in enumerate(instances):
        witness = q_witness(case)
        optimum = None if witness is None else witness["cost"]
        adaptive = tree_optimum(case)
        assert optimum == adaptive, (case, witness, adaptive)
        counts[case.get("name", "external")] += 1
        counts["feasible" if witness is not None else "infeasible"] += 1
        if witness is not None:
            check_witness(case, witness)
        if i in rust_answers:
            text = rust_answers[i]
            if text == "none":
                assert optimum is None, (case, text, optimum)
            else:
                value, q = map(int, text.split(","))
                columns, h, t, f, a, hc, rc = normalize(case)
                returned = {"q": q, "hints": [j for j in range(h) if q & (1 << j)],
                            "raw": [j for j in a if xor_dot(q, columns[j])], "cost": value}
                check_witness(case, returned)
                assert value == optimum, (case, text, optimum)
        entry = {"case": case, "witness": witness, "adaptive_optimum": adaptive}
        stream.update(json.dumps(entry, sort_keys=True, separators=(",", ":")).encode() + b"\n")
        if args.cases:
            retained.append(entry)
    sources = ["complexity/GRAPHIC_DECODER.md", "complexity/graphic_decoder.rs",
               "complexity/verify_graphic_decoder.py", "encoding/verify_adaptive_decoder.py",
               "encoding/GRAPHIC_DECODER_REVIEW.md", "lifecycle/CROSS_PROOF_REVIEW.md"]
    receipt = {"schema": 1, "status": "passed", "fixed_parent": "e4743a0748e783bebbd7746edddb78c878ee7ef4",
               "scope": "fixed independent-bit encodings; full q enumeration and exact finite decision trees",
               "cases": len(instances), "counts": dict(sorted(counts.items())),
               "rust_compared": len(rust_answers), "controls": controls(),
               "canonical_case_witness_stream_sha256": stream.hexdigest(),
               "rust_input_sha256": digest(("\n".join(s for _, s in input_lines) + "\n").encode()) if args.rust else None,
               "rust_stdout_sha256": digest(rust_stdout.encode()) if args.rust else None,
               "source_sha256": {str(Path(__file__).name): digest(Path(__file__).read_bytes()),
                                  **{s: digest((parent / s).read_bytes()) for s in sources}},
               "H5_search_executed": False, "hardware_timings": False,
               "independence": "new tuple-partition truth-table DP and coefficient expansion; no candidate or cut imports"}
    if retained:
        receipt["witnesses"] = retained
    args.out.write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({"status": "passed", "cases": len(instances), "rust_compared": len(rust_answers),
                      "feasible": counts["feasible"], "infeasible": counts["infeasible"]}))


if __name__ == "__main__":
    main()
