#!/usr/bin/env python3
"""One bounded positive-witness attempt in the two-slice union, no selector.

UNSAT is deliberately not an accepted negative result without a proof checker.
"""
import argparse
import hashlib
import json
from collections import defaultdict
from pathlib import Path
import check_seed as model
import search_selector as search

MASKS = ((3, 5, 9, 3), (3, 5, 6, 3))
ROOT = Path(__file__).parent


def formula():
    states = model.arrays()
    graph = model.game(states)
    ids = [i for i, s in enumerate(states)
           if any(search.accepts(s, masks) for masks in MASKS)]
    variable = {i: j + 1 for j, i in enumerate(ids)}
    clauses = [[variable[states.index((-1, -1, -1, -1))]]]
    by_visible = defaultdict(list)
    for i in ids:
        by_visible[model.project(states[i])].append(variable[i])
    exclusions = 0
    for same in by_visible.values():
        for a in range(len(same)):
            for b in range(a):
                clauses.append([-same[a], -same[b]])
                exclusions += 1
    for i in ids:
        for _, targets in graph[i]:
            clauses.append([-variable[i]] + [variable[j] for j in targets
                                               if j in variable])
    encoded = f"p cnf {len(ids)} {len(clauses)}\n" + "".join(
        " ".join(map(str, row)) + " 0\n" for row in clauses)
    metadata = {"model": "two balanced local slices union, no physical selector",
                "masks": MASKS, "variables": len(ids), "clauses": len(clauses),
                "visible_patterns": len(by_visible), "exclusion_clauses": exclusions,
                "ordered_dimacs_sha256": hashlib.sha256(encoded.encode()).hexdigest(),
                "internal_timeout_ms": 20000, "external_timeout_seconds": 40,
                "negative_certificate_checker": None,
                "negative_verdict_without_certificate": "not_accepted"}
    return [states[i] for i in ids], clauses, metadata


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=("--prepare", "--run"))
    # Keep the CLI verbs explicit while avoiding ambiguous optional arguments.
    import sys
    if sys.argv[1:] not in (["--prepare"], ["--run"]):
        raise SystemExit("usage: synthesize_zero.py --prepare|--run")
    mode = sys.argv[1]
    states, clauses, metadata = formula()
    if mode == "--prepare":
        (ROOT / "zero-plan.json").write_text(json.dumps(metadata, indent=2) + "\n")
        print(json.dumps(metadata, indent=2))
        return
    frozen = json.loads((ROOT / "zero-plan.json").read_text())
    assert frozen == json.loads(json.dumps(metadata)), "frozen formula changed"
    import z3
    solver = z3.Solver()
    solver.set(timeout=metadata["internal_timeout_ms"], random_seed=26)
    literals = [None] + [z3.Bool(f"a{i}") for i in range(1, len(states) + 1)]
    solver.add([z3.Or([literals[v] if v > 0 else z3.Not(literals[-v]) for v in row])
                for row in clauses])
    result = solver.check()
    receipt = dict(metadata, solver_version=z3.get_version_string(),
                   solver_reply=str(result), accepted_verdict=None)
    if result == z3.sat:
        assignment = solver.model()
        active = [list(s) for i, s in enumerate(states, start=1)
                  if z3.is_true(assignment.eval(literals[i], model_completion=True))]
        receipt["selected_exact_arrays"] = active
        receipt["status"] = "positive_witness_awaiting_independent_check"
    elif result == z3.unsat:
        receipt["status"] = "solver_reported_unsat_without_checked_certificate_no_verdict"
    else:
        receipt["status"] = "inconclusive"
        receipt["reason_unknown"] = solver.reason_unknown()
    (ROOT / "zero-results.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps({k: v for k, v in receipt.items() if k != "selected_exact_arrays"},
                     indent=2))


if __name__ == "__main__":
    main()
