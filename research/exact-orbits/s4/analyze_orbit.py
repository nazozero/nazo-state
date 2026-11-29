#!/usr/bin/env python3
"""Small combinatorial analysis of the fixed 79-row family; no SAT.

Checks the operation-labelled vacancy-cycle bridge, its support obstruction,
full-orbit fiber structure and comparison-polynomial degree certificates.
Does not re-run the family discovery or replace the full closure checker.
"""
import hashlib
import itertools
import json
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).parent
CANDIDATE = ROOT.parent / "orbits/rank-two-vacancy-candidate.json"
EXPECTED = "4b7207d7c386a966caf0dfdb73a411c171962d844732096d12fd6a15f2662fca"


def mul(a, b):
    return tuple(a[b[i]] for i in range(len(a)))


def inverse(a):
    return tuple(a.index(i) for i in range(len(a)))


def cycles_at(n, q, budget):
    result = {tuple(range(n))}
    for length in range(1, min(budget, n - 1) + 1):
        for seq in itertools.permutations([i for i in range(n) if i != q], length):
            cycle = (q,) + seq
            p = list(range(n))
            for a, b in zip(cycle, cycle[1:] + cycle[:1]):
                p[a] = b
            result.add(tuple(p))
    return result


def vacancy_paths(n, q, budget):
    initial = tuple(-1 if i == q else i for i in range(n))
    todo = [(initial, frozenset(), ())]
    endpoints = {}
    while todo:
        slots, moved, trace = todo.pop()
        # Convert literal key slots to the placeholder residue->position map.
        endpoint = tuple(slots.index(-1) if i == q else slots.index(i)
                         for i in range(n))
        endpoints.setdefault(endpoint, trace)
        if len(moved) == budget:
            continue
        hole = slots.index(-1)
        for source, key in enumerate(slots):
            if key >= 0 and key not in moved:
                after = list(slots)
                after[hole], after[source] = key, -1
                todo.append((tuple(after), moved | {key}, trace + ((source, hole),)))
    return endpoints


def check_bridge():
    permutations = tuple(itertools.permutations(range(4)))
    counts = []
    witnesses = {}
    for q in range(4):
        for d in (0, 1, 2, 3):
            algebraic = cycles_at(4, q, d)
            paths = vacancy_paths(4, q, d)
            assert algebraic == set(paths), "cycle family differs from vacancy paths"
            products = {mul(a, inverse(b)) for a in algebraic for b in algebraic}
            counts.append({"q": q, "budget": d, "faces": len(algebraic),
                           "relative_permutations": len(products)})
            if d == 2:
                assert products == set(permutations)
                for g in permutations:
                    a, b = min((a, b) for a in algebraic for b in algebraic
                               if mul(a, inverse(b)) == g)
                    witnesses[f"{q}:{''.join(map(str, g))}"] = [a, b]
                    # Check common faces for every old full permutation too.
                    for old in permutations:
                        new = mul(old, g)
                        face = mul(old, a)
                        assert face == mul(new, b)
                        for full in (old, new):
                            changed = [i for i in range(4)
                                       if i != q and full[i] != face[i]]
                            assert len(changed) <= 2
                            slots = [-1] * 4
                            for key in range(4):
                                if key != q:
                                    slots[full[key]] = key
                            pending = set(changed)
                            while pending:
                                key = next(k for k in pending if slots[face[k]] == -1)
                                src = slots.index(key)
                                slots[face[key]], slots[src] = key, -1
                                pending.remove(key)
    barriers = []
    for d in range(1, 5):
        n, q = 2 * d + 1, 0
        family = cycles_at(n, q, d)
        target = tuple([0] + list(range(2, n)) + [1])
        assert target[0] == 0
        # Given alpha, beta is forced by alpha beta^-1 = target.
        candidates = [a for a in family if mul(inverse(target), a) in family]
        assert not candidates
        barriers.append({"budget": d, "slots": n, "face_family": len(family),
                         "target": target, "common_faces": 0})
    return counts, witnesses, barriers


def rref(rows, columns):
    rows = list(rows)
    pivots = []
    row = 0
    for column in range(columns):
        other = next((i for i in range(row, len(rows)) if rows[i] >> column & 1), None)
        if other is None:
            continue
        rows[row], rows[other] = rows[other], rows[row]
        for i in range(len(rows)):
            if i != row and rows[i] >> column & 1:
                rows[i] ^= rows[row]
        pivots.append(column)
        row += 1
    return rows, pivots


def nullspace(rows, columns):
    reduced, pivots = rref(rows, columns)
    basis = []
    for free in sorted(set(range(columns)) - set(pivots)):
        v = 1 << free
        for i, p in enumerate(pivots):
            if reduced[i] >> free & 1:
                v |= 1 << p
        assert all((v & row).bit_count() % 2 == 0 for row in rows)
        basis.append(v)
    return basis


def solve_coefficients(rows, outputs, columns):
    combined = [row | (output << columns) for row, output in zip(rows, outputs)]
    reduced, pivots = rref(combined, columns)
    if any(row & ((1 << columns) - 1) == 0 and row >> columns & 1 for row in reduced):
        return None, len(pivots)
    solution = sum(((reduced[i] >> columns) & 1) << p for i, p in enumerate(pivots))
    assert all((row & solution).bit_count() % 2 == output for row, output in zip(rows, outputs))
    return solution, len(pivots)


def analyze_family(family):
    full = {}
    fibers = defaultdict(list)
    layer_counts = Counter()
    duplicate_counts = Counter()
    lower_distinct_counts = Counter()
    for state in family:
        residues = [x // 2 for x in state if x >= 0]
        n, r = len(residues), len(set(residues))
        layer_counts[n, r] += 1
        if n == r and n in (2, 3):
            h = tuple(next(x % 2 for x in state if x // 2 == q) for q in range(r))
            lower_distinct_counts[n, h] += 1
        if n == 4 and r == 3:
            repeated = next(q for q in range(3) if residues.count(q) == 2)
            homes = ''.join(str(next(x % 2 for x in state if x // 2 == q))
                            for q in range(3) if q != repeated)
            duplicate_counts[repeated, homes] += 1
        if n == r == 4:
            p = tuple(next(slot for slot, key in enumerate(state) if key // 2 == q)
                      for q in range(4))
            h = tuple(state[p[q]] % 2 for q in range(4))
            assert p not in full
            full[p] = h
            fibers[h].append(p)
    permutations = tuple(itertools.permutations(range(4)))
    assert set(full) == set(permutations)
    for h in itertools.product((0, 1), repeat=2):
        assert lower_distinct_counts[2, h] == 1 + h[1]
    for h in itertools.product((0, 1), repeat=3):
        assert lower_distinct_counts[3, h] == 1 + bool(h[1] or h[0] * h[2])
    for h in itertools.product((0, 1), repeat=4):
        indicator = bool(h[0] * h[2] or h[1] * h[2] or h[1] * h[3])
        assert len(fibers[h]) == 1 + indicator
    assert fibers[(0, 0, 0, 0)] == [(1, 2, 3, 0)]
    for g in permutations[1:]:
        assert any(full[mul(p, g)] != full[p] for p in permutations)
        assert any(full[mul(g, p)] != full[p] for p in permutations)

    pairs = tuple(itertools.combinations(range(4), 2))
    comparison_bits = [sum(int(p[i] < p[j]) << t for t, (i, j) in enumerate(pairs))
                       for p in permutations]
    degree_data = []
    cubic_coefficients = []
    lower_witnesses = []
    for degree in range(4):
        monomials = [mask for mask in range(64) if mask.bit_count() <= degree]
        evaluations = [sum(int(bits & mask == mask) << j
                           for j, mask in enumerate(monomials)) for bits in comparison_bits]
        solved = [solve_coefficients(evaluations, [full[p][q] for p in permutations],
                                     len(monomials)) for q in range(4)]
        degree_data.append({"degree": degree, "evaluation_rank": solved[0][1],
                            "home_bits_representable": [s is not None for s, _ in solved]})
        if degree == 3:
            assert all(solution is not None for solution, _ in solved)
            cubic_coefficients = [[mask for j, mask in enumerate(monomials) if solution >> j & 1]
                                  for solution, _ in solved]
        if degree == 2:
            transpose = [sum(int(row >> j & 1) << i for i, row in enumerate(evaluations))
                         for j in range(len(monomials))]
            basis = nullspace(transpose, 24)
            null_vectors = [0]
            for v in basis:
                null_vectors += [old ^ v for old in null_vectors]
            assert len(basis) == 6
            for q in range(4):
                output = sum(full[p][q] << i for i, p in enumerate(permutations))
                witness = min((v for v in null_vectors if (v & output).bit_count() % 2),
                              key=lambda v: (v.bit_count(), v))
                selected = [permutations[i] for i in range(24) if witness >> i & 1]
                # Direct parity certificate: every quadratic monomial sums to0,
                # while the desired output sums to1 on the same exact inputs.
                assert all(sum(int(comparison_bits[i] & mask == mask)
                               for i in range(24) if witness >> i & 1) % 2 == 0
                           for mask in monomials)
                assert sum(full[p][q] for p in selected) % 2 == 1
                lower_witnesses.append({"home_rank": q, "permutations": selected})
    return {
        "normalized_layer_counts": [{"occupancy": n, "distinct_residues": r, "states": count}
                                     for (n, r), count in sorted(layer_counts.items())],
        "full_distinct_visible_permutations": len(full),
        "full_home_fibers": {''.join(map(str, h)): ps for h, ps in sorted(fibers.items())},
        "fiber_formula": "1 + indicator(h0*h2 OR h1*h2 OR h1*h3)",
        "lower_distinct_multiplicities": [{"occupancy": n, "homes": h, "states": count}
                                           for (n, h), count in sorted(lower_distinct_counts.items())],
        "full_single_double_counts": [{"doubled_rank": q, "single_homes": h, "states": count}
                                      for (q, h), count in sorted(duplicate_counts.items())],
        "nontrivial_fixed_left_or_right_coset_invariance": False,
        "comparison_variable_order": pairs,
        "comparison_degree_analysis": degree_data,
        "cubic_monomials_by_home_rank": cubic_coefficients,
        "quadratic_impossibility_parity_witnesses": lower_witnesses,
        "polynomial_bound_is_only_for_this_decoder_and_this_feature_basis": True,
    }


def main():
    raw = CANDIDATE.read_bytes()
    assert hashlib.sha256(raw).hexdigest() == EXPECTED
    family = [tuple(row) for row in json.loads(raw)["selected_normalized_exact_states"]]
    counts, witnesses, barriers = check_bridge()
    result = {"candidate_sha256": EXPECTED, "source_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              "no_solver_invoked": True,
              "vacancy_cycle_bridge_counts": counts,
              "four_slot_common_face_factors": witnesses,
              "fixed_q_cycle_support_barriers": barriers,
              "family_structure": analyze_family(family),
              "all_checks_passed": True}
    (ROOT / "orbit-structure-results.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({"all_checks_passed": True, "factor_witnesses": len(witnesses),
                      "checked_fixed_q_barriers": len(barriers),
                      "full_comparison_degrees": result["family_structure"]["comparison_degree_analysis"]},
                     indent=2))


if __name__ == "__main__":
    main()
