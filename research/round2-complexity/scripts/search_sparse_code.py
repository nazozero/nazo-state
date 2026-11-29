#!/usr/bin/env python3
"""Finite GF(2) sparse-index-code search; default action does not solve.

Target only: k=3, d=1, H=5, nonzero column weights <=2.
The witness checker uses Python integers/Gaussian elimination, not Z3.
"""

import argparse
from datetime import datetime, timezone
from functools import reduce
import hashlib
from itertools import combinations
import json
from pathlib import Path
import platform
import sys
import time


K, D, H, COLUMN_LIMIT = 3, 1, 5, 2
ROOT = Path(__file__).resolve().parent.parent


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def gf2_solve(equations):
    """Return an integer solution mask, or None for inconsistent equations.

    An equation (a,b) means parity(a & unknown)=b. Pivots are the
    highest set bit; ascending back substitution sets free bits to zero.
    """
    pivots = {}
    for coefficients, rhs in equations:
        while coefficients:
            p = coefficients.bit_length() - 1
            if p not in pivots:
                pivots[p] = (coefficients, rhs)
                break
            row, bit = pivots[p]
            coefficients ^= row
            rhs ^= bit
        else:
            if rhs:
                return None
    solution = 0
    for p in sorted(pivots):
        row, rhs = pivots[p]
        if rhs ^ ((row & solution).bit_count() & 1):
            solution |= 1 << p
    return solution


def check_witness(witness):
    """Reconstruct constraints independently and check every basis input.

    The solver uses bit-mask distances. This checker builds Python sets
    and intersection sizes, and obtains its own decoders by elimination.
    No solver or solver-returned truth value is trusted here.
    """
    slots = [frozenset(t) for t in combinations(range(6), 3)]
    columns = witness["columns"]
    if witness["slots"] != [sorted(s) for s in slots]:
        raise ValueError("unexpected slot ordering")
    if len(columns) != 20 or any(
        type(c) is not int or c <= 0 or c >= 32 or c.bit_count() > 2
        for c in columns
    ):
        raise ValueError("invalid 5-row nonzero sparse columns")
    supplied = witness.get("solver_decoders")
    if supplied is not None and (
        len(supplied) != 20
        or any(type(q) is not int or not 0 <= q < 32 for q in supplied)
    ):
        raise ValueError("invalid supplied decoder masks")
    recovered, best, reads = [], [], []
    basis_checks = 0
    for s, target in enumerate(slots):
        unavailable = [t for t, other in enumerate(slots)
                       if len(target & other) >= 2]
        available = [t for t, other in enumerate(slots)
                     if len(target & other) < 2]
        equations = [(columns[t], int(t == s)) for t in unavailable]
        q = gf2_solve(equations)
        if q is None:
            raise ValueError(f"query {s}: no decoder exists")
        recovered.append(q)
        valid = [candidate for candidate in range(32)
                 if all(((candidate & a).bit_count() & 1) == b
                        for a, b in equations)]
        costs = lambda candidate: candidate.bit_count() + sum(
            (candidate & columns[t]).bit_count() & 1 for t in available
        )
        minimum = min(valid, key=lambda candidate: (costs(candidate), candidate))
        best.append(minimum)
        reads.append(costs(minimum))
        decoders = [q, minimum]
        if supplied is not None:
            decoders.append(supplied[s])
        for decoder in decoders:
            for t in range(20):
                coefficient = (decoder & columns[t]).bit_count() & 1
                # The same coefficient of an available raw word cancels it.
                if t in available:
                    coefficient ^= (decoder & columns[t]).bit_count() & 1
                if coefficient != int(t == s):
                    raise ValueError(f"bad basis coefficient at ({s}, {t})")
                basis_checks += 1
    return {
        "passed": True,
        "method": "Python integer Gaussian elimination plus all basis coefficients",
        "independent_of_z3": True,
        "queries": 20,
        "basis_checks": basis_checks,
        "basis_checks_per_decoder_family": 400,
        "gaussian_decoder_masks": recovered,
        "minimum_read_decoder_masks": best,
        "minimum_payload_reads_per_query": reads,
        "column_weights": [c.bit_count() for c in columns],
        "total_hint_update_incidence": sum(c.bit_count() for c in columns),
        "payload_read_scope": "hint/raw words only; routing metadata and coherence excluded",
    }


def build_solver(timeout_ms, seed, symmetry):
    import z3

    slots = list(combinations(range(2 * K), K))
    masks = [sum(1 << i for i in s) for s in slots]
    solver = z3.Solver()
    solver.set(timeout=timeout_ms, random_seed=seed)
    g = [[z3.Bool(f"g_{row}_{t}") for t in range(20)] for row in range(H)]
    q = [[z3.Bool(f"q_{s}_{row}") for row in range(H)] for s in range(20)]
    for t in range(20):
        column = [g[row][t] for row in range(H)]
        solver.add(z3.Or(column))
        solver.add(z3.PbLe([(bit, 1) for bit in column], COLUMN_LIMIT))
    for s, smask in enumerate(masks):
        for t, tmask in enumerate(masks):
            if (smask & ~tmask).bit_count() <= D:
                parity = reduce(z3.Xor, (
                    z3.And(q[s][row], g[row][t]) for row in range(H)
                ), z3.BoolVal(False))
                solver.add(parity == z3.BoolVal(s == t))
    if symmetry == "first-column":
        # Row permutations preserve all constraints and column weights.
        # Every nonzero weight-1/2 first column can be moved to mask 1/3.
        solver.add(z3.Or([
            z3.And([g[row][0] == z3.BoolVal(bool(mask & (1 << row)))
                    for row in range(H)]) for mask in (1, 3)
        ]))
    return z3, solver, slots, g, q


def save(path, value):
    # The complete pre-solve model is saved before the expensive call.
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def solve(args):
    z3, solver, slots, g, q = build_solver(args.timeout_ms, args.seed, args.symmetry)
    smt2 = solver.to_smt2()
    record = {
        "schema": 1,
        "started_utc": datetime.now(timezone.utc).isoformat(),
        "status": "prepared_not_completed",
        "target": {"k": K, "d": D, "L": 20, "H": H,
                   "field": "GF(2)", "max_column_weight": COLUMN_LIMIT},
        "command": sys.argv,
        "python": platform.python_version(),
        "z3": z3.get_version_string(),
        "timeout_ms": args.timeout_ms,
        "seed": args.seed,
        "symmetry": args.symmetry,
        "script_sha256": sha256(Path(__file__).read_bytes()),
        "smt2_sha256": sha256(smt2.encode()),
        "smt2": smt2,
        "proof_certificate_checked": False,
        "novelty_claim": False,
    }
    if args.output.exists() and not args.replace:
        raise SystemExit("Output exists; use --replace only after preserving its checkpoint")
    save(args.output, record)
    started = time.monotonic()
    try:
        result = solver.check()
        record["solver_seconds"] = time.monotonic() - started
        record["status"] = str(result)
        statistics = solver.statistics()
        record["solver_statistics"] = {
            key: statistics.get_key_value(key) for key in statistics.keys()
        }
        if result == z3.sat:
            model = solver.model()
            mask = lambda variables: sum(
                1 << row for row, bit in enumerate(variables)
                if z3.is_true(model.eval(bit, model_completion=True))
            )
            record["witness"] = {
                "slots": [list(s) for s in slots],
                "columns": [mask([g[row][t] for row in range(H)]) for t in range(20)],
                "solver_decoders": [mask(q[s]) for s in range(20)],
            }
            save(args.output, record)
            record["witness_check"] = check_witness(record["witness"])
            record["conclusion"] = "Existence in the specified finite model; no optimality claim"
        elif result == z3.unsat:
            record["conclusion"] = (
                "Z3 reports no witness in this finite encoding; no independently checked UNSAT proof"
            )
        else:
            record["reason_unknown"] = solver.reason_unknown()
            record["conclusion"] = "Unresolved; unknown/timeout is not an impossibility result"
    except BaseException as error:
        record["solver_seconds"] = time.monotonic() - started
        record["status"] = "error_or_interrupted"
        record["error"] = repr(error)
        save(args.output, record)
        raise
    save(args.output, record)
    print(json.dumps({key: value for key, value in record.items()
                      if key not in {"smt2", "solver_statistics"}}, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("plan", "solve", "check"), nargs="?", default="plan")
    parser.add_argument("--timeout-ms", type=int, default=30000)
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--symmetry", choices=("first-column", "none"), default="first-column")
    parser.add_argument("--output", type=Path, default=ROOT / "evidence" / "sparse-code.json")
    parser.add_argument("--replace", action="store_true")
    args = parser.parse_args()
    if not 1 <= args.timeout_ms <= 30000:
        parser.error("each solver call must request between 1 and 30000 milliseconds")
    if args.action == "plan":
        print(json.dumps({"status": "not_run", "k": K, "d": D, "L": 20,
                          "H": H, "max_column_weight": COLUMN_LIMIT,
                          "boolean_variables": 200, "parity_constraints": 200,
                          "timeout_ms": args.timeout_ms, "symmetry": args.symmetry}, indent=2))
    elif args.action == "check":
        record = json.loads(args.output.read_text())
        print(json.dumps(check_witness(record["witness"]), indent=2))
    else:
        solve(args)


if __name__ == "__main__":
    main()
