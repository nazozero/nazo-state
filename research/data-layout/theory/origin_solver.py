#!/usr/bin/env python3
"""Finite zero-state origin dictionary feasibility; opaque identities are preserved.

A positive result requires exact, independent witness verification. A numerical
MILP infeasibility status is not a formal UNSAT certificate.
"""

import argparse
from collections import defaultdict
from hashlib import sha256
from itertools import combinations, permutations
import json
from math import comb, perm
from pathlib import Path
import platform
import time

EMPTY = -1


def visible(state):
    return tuple(EMPTY if key == EMPTY else key // 2 for key in state)


def concrete_states(slots, residues):
    states = []
    for count in range(min(slots, 2 * residues) + 1):
        for positions in combinations(range(slots), count):
            for keys in permutations(range(2 * residues), count):
                state = [EMPTY] * slots
                for position, key in zip(positions, keys):
                    state[position] = key
                states.append(tuple(state))
    return states


def requested_operations(state, residues):
    present = set(state) - {EMPTY}
    if EMPTY in state:
        for key in range(2 * residues):
            if key not in present:
                yield "insert", key
    for key in sorted(present):
        yield "delete", key


def action_successors(state, operation, key, moves):
    """Generate actual legal actions, rather than permitting payload relabeling."""
    output = set()
    if operation == "insert":
        free = [i for i, item in enumerate(state) if item == EMPTY]
        for destination in free:
            after = list(state)
            after[destination] = key
            output.add(tuple(after))
        if moves:
            for source, item in enumerate(state):
                if item == EMPTY:
                    continue
                for destination in free:
                    relocated = list(state)
                    relocated[destination] = item
                    relocated[source] = EMPTY
                    for insertion, existing in enumerate(relocated):
                        if existing == EMPTY:
                            after = relocated.copy()
                            after[insertion] = key
                            output.add(tuple(after))
    else:
        after_delete = list(state)
        after_delete[after_delete.index(key)] = EMPTY
        output.add(tuple(after_delete))
        if moves:
            for source, item in enumerate(after_delete):
                if item == EMPTY:
                    continue
                for destination, existing in enumerate(after_delete):
                    if existing == EMPTY:
                        after = after_delete.copy()
                        after[destination] = item
                        after[source] = EMPTY
                        output.add(tuple(after))
    return output


def verify_witness(slots, residues, moves, selected):
    """Independent exact checker: does not call action_successors or the MILP.

    For d<=1, preserving the key set and moving at most d surviving identities
    characterizes legal one-record insert/delete transitions. The moved record
    can only enter a previously empty or just-deleted slot, because every other
    survivor remains fixed. This also preserves arbitrary opaque payloads.
    """
    if moves not in (0, 1):
        raise ValueError("checker supports exactly zero or one relocation")
    selected = [tuple(state) for state in selected]
    if len(set(selected)) != len(selected):
        raise ValueError("duplicate concrete state")
    if (EMPTY,) * slots not in selected:
        raise ValueError("empty state is absent")
    decoders = {}
    by_keyset = defaultdict(list)
    for state in selected:
        if len(state) != slots:
            raise ValueError("incorrect slot count")
        live = [key for key in state if key != EMPTY]
        if any(not isinstance(key, int) or not 0 <= key < 2 * residues for key in live):
            raise ValueError("out-of-domain key identity")
        if len(set(live)) != len(live):
            raise ValueError("duplicate exact key in a state")
        observation = tuple(EMPTY if key == EMPTY else key // 2 for key in state)
        if observation in decoders:
            raise ValueError("two home assignments share one visible state")
        decoders[observation] = state
        positions = {key: i for i, key in enumerate(state) if key != EMPTY}
        by_keyset[frozenset(live)].append((state, positions))

    checked = 0
    largest_movement = 0
    for state in selected:
        before = {key: i for i, key in enumerate(state) if key != EMPTY}
        current_keys = frozenset(before)
        operations = [("delete", key) for key in sorted(current_keys)]
        if len(current_keys) < slots:
            operations += [
                ("insert", key)
                for key in range(2 * residues)
                if key not in current_keys
            ]
        for operation, key in operations:
            wanted = (
                current_keys | {key}
                if operation == "insert"
                else current_keys - {key}
            )
            survivors = current_keys if operation == "insert" else wanted
            found = False
            # Lexicographic selection defines a deterministic winning policy.
            for _, after in sorted(by_keyset.get(wanted, []), key=lambda item: item[0]):
                changed = sum(before[item] != after[item] for item in survivors)
                if changed <= moves:
                    largest_movement = max(largest_movement, changed)
                    found = True
                    break
            if not found:
                raise ValueError(f"closure failure: {state}, {operation} {key}")
            checked += 1
    return {
        "verified": True,
        "method": "exact independent keyset/position checker",
        "selected_states": len(selected),
        "unique_visible_states": len(decoders),
        "operations_verified": checked,
        "largest_existing_record_relocations": largest_movement,
        "policy": "lexicographically first selected successor preserving identities",
    }


def solve(args):
    import numpy as np
    import scipy
    from scipy.optimize import Bounds, LinearConstraint, milp
    from scipy.sparse import coo_matrix

    started = time.perf_counter()
    states = concrete_states(args.slots, args.residues)
    expected = sum(
        comb(args.slots, n) * perm(2 * args.residues, n)
        for n in range(min(args.slots, 2 * args.residues) + 1)
    )
    assert len(states) == expected
    state_index = {state: i for i, state in enumerate(states)}
    groups = defaultdict(list)
    for i, state in enumerate(states):
        groups[visible(state)].append(i)

    row_indices, columns, data, upper = [], [], [], []

    def row(terms, bound):
        index = len(upper)
        for column, coefficient in terms:
            row_indices.append(index)
            columns.append(column)
            data.append(coefficient)
        upper.append(bound)

    for group in groups.values():
        row(((index, 1) for index in group), 1)
    visible_rows = len(upper)
    for index, state in enumerate(states):
        for operation, key in requested_operations(state, args.residues):
            successors = action_successors(state, operation, key, args.moves)
            assert successors
            terms = [(index, 1)]
            terms.extend((state_index[target], -1) for target in sorted(successors))
            row(terms, 0)

    count = len(states)
    matrix = coo_matrix(
        (np.asarray(data, dtype=float), (row_indices, columns)),
        shape=(len(upper), count),
    ).tocsc()
    lower_bounds = np.zeros(count)
    upper_bounds = np.ones(count)
    empty_index = state_index[(EMPTY,) * args.slots]
    lower_bounds[empty_index] = upper_bounds[empty_index] = 1
    options = {
        "time_limit": args.time_limit,
        "presolve": True,
        "mip_rel_gap": 0.0,
        "threads": 1,
    }
    build_seconds = time.perf_counter() - started
    solve_start = time.perf_counter()
    result = milp(
        c=np.zeros(count),
        integrality=np.ones(count, dtype=np.uint8),
        bounds=Bounds(lower_bounds, upper_bounds),
        constraints=LinearConstraint(matrix, -np.inf, np.asarray(upper)),
        options=options,
    )
    solve_seconds = time.perf_counter() - solve_start
    report = {
        "format_version": 1,
        "model": {
            "slots": args.slots,
            "residues": args.residues,
            "max_existing_record_relocations": args.moves,
            "explicit_origin_state_bits": 0,
            "key_encoding": "2 * residue + home; home in {0,1}; empty=-1",
            "payloads": "opaque; surviving exact key identities must remain associated",
        },
        "scope": "finite alphabet only; no general-universe or novelty claim",
        "source_sha256": sha256(Path(__file__).read_bytes()).hexdigest(),
        "runtime": {"python": platform.python_version(), "scipy": scipy.__version__},
        "counts": {
            "concrete_states": count,
            "visible_patterns": len(groups),
            "decoder_uniqueness_constraints": visible_rows,
            "closure_constraints": len(upper) - visible_rows,
            "constraints_total": len(upper),
            "matrix_nonzeros": int(matrix.nnz),
        },
        "options": options,
        "timing_seconds": {"build": build_seconds, "solve": solve_seconds},
        "solver": {
            "backend": "scipy.optimize.milp / HiGHS",
            "status": int(result.status),
            "success": bool(result.success),
            "message": str(result.message),
        },
        "classification": "no_verified_witness",
    }
    if result.x is not None and np.isfinite(result.x).all():
        rounded = np.rint(result.x)
        fractional = float(np.max(np.abs(result.x - rounded)))
        report["solver"]["maximum_fractionality"] = fractional
        if fractional <= 1e-6:
            selected = [states[i] for i, chosen in enumerate(rounded) if chosen > 0.5]
            try:
                verification = verify_witness(
                    args.slots, args.residues, args.moves, selected
                )
            except ValueError as error:
                report["verification"] = {"verified": False, "error": str(error)}
            else:
                report["classification"] = "finite_feasible_witness_verified"
                report["verification"] = verification
                report["selected_states"] = [list(state) for state in sorted(selected)]
    if result.status == 2:
        if report["classification"] == "finite_feasible_witness_verified":
            report["solver"]["status_witness_contradiction"] = True
            report["solver"]["interpretation"] = (
                "Exact verified witness takes precedence over numerical infeasibility"
            )
        else:
            report["classification"] = "numerical_infeasibility_without_formal_certificate"
            report["certificate_limit"] = (
                "MILP numerical status is not an independently checkable UNSAT proof"
            )
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--slots", type=int, default=4)
    parser.add_argument("--residues", type=int, default=3)
    parser.add_argument("--moves", type=int, choices=(0, 1), default=1)
    parser.add_argument("--time-limit", type=float, default=30.0)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--check-witness", type=Path)
    args = parser.parse_args()
    if args.check_witness:
        saved = json.loads(args.check_witness.read_text())
        model = saved["model"]
        checked = verify_witness(
            model["slots"], model["residues"],
            model["max_existing_record_relocations"], saved["selected_states"]
        )
        print(json.dumps(checked, indent=2))
        return
    if args.slots < 2 or args.residues < 1 or not 0 < args.time_limit <= 30:
        parser.error("slots>=2, residues>=1, and 0<time-limit<=30 are required")
    report = solve(args)
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, separators=(",", ":")) + "\n")
    summary = {key: value for key, value in report.items() if key != "selected_states"}
    if args.output:
        summary["result_file"] = str(args.output)
    elif "selected_states" in report:
        summary["selected_states"] = report["selected_states"]
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
