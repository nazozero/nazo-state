#!/usr/bin/env python3
"""Independent small adversarial checks for CROSS_PROOF_REVIEW.md.

No candidate verifier or implementation is imported. No timing claim is made.
The zero-transcript proof and general incidence arguments are analytic; these
checks try to expose small counterexamples and record a real ordering witness.
"""
from functools import lru_cache
from itertools import combinations, product
from pathlib import Path
import hashlib
import json


def rank(rows):
    pivots = {}
    for row in rows:
        while row:
            p = row.bit_length() - 1
            if p not in pivots:
                pivots[p] = row
                break
            row ^= pivots[p]
    return len(pivots)


def ends(mask):
    bits = [i + 1 for i in range(mask.bit_length()) if mask >> i & 1]
    return (0, bits[0]) if len(bits) == 1 else tuple(bits)


def rigidity():
    reports = []
    for n in range(3, 7):
        for m in (n - 1, n):
            possible = [r for r in range(1, 1 << m) if r.bit_count() <= 2]
            examined = accepted = grounded = ungrounded = swaps = 0
            for rows in combinations(possible, n):
                examined += 1
                total = 0
                for row in rows:
                    total ^= row
                if total or rank(rows) != n - 1:
                    continue
                accepted += 1
                degree = {}
                adj = {}
                for row in rows:
                    a, b = ends(row)
                    degree[a] = degree.get(a, 0) + 1
                    degree[b] = degree.get(b, 0) + 1
                    adj.setdefault(a, []).append(b)
                    adj.setdefault(b, []).append(a)
                assert len(degree) == n and set(degree.values()) == {2}
                seen = set()
                pending = [next(iter(degree))]
                while pending:
                    v = pending.pop()
                    if v not in seen:
                        seen.add(v)
                        pending.extend(adj[v])
                assert len(seen) == n
                is_grounded = 0 in degree
                grounded += is_grounded
                ungrounded += not is_grounded
                min_support = {}
                for repair in range(1 << m):
                    difference = sum((((row & repair).bit_count() & 1) << i)
                                     for i, row in enumerate(rows))
                    weight = repair.bit_count()
                    min_support[difference] = min(weight, min_support.get(difference, m + 1))
                worst = 0
                for i, j in combinations(range(n), 2):
                    count = min_support[(1 << i) | (1 << j)]
                    worst = max(worst, count)
                    swaps += 1
                assert worst == (n - 1 if is_grounded else n // 2)
            reports.append({"n": n, "available_symbol_columns": m,
                            "distinct_row_sets_examined": examined,
                            "rank_n_minus_one_zero_sum_sets": accepted,
                            "grounded_cycles": grounded, "ungrounded_cycles": ungrounded,
                            "swap_support_checks": swaps})
    return reports


def current_tree_witness():
    def parent(v):
        return 0 if v <= 3 else (v - 2) // 2

    witness = None
    smaller_cases = 0
    for n in range(3, 6):
        for start_a, start_b in combinations(range(n), 2):
            a, b = start_a, start_b
            edges, boundary = [], set()
            while a != b:
                v = max(a, b)
                p = parent(v)
                edges.append((v, p))
                for t in (v, p):
                    if t in boundary:
                        boundary.remove(t)
                    else:
                        boundary.add(t)
                if len(boundary) == 4:
                    witness = {"n": n, "swap": [start_a, start_b],
                               "partial_edge_sequence": edges,
                               "boundary": sorted(boundary)}
                    break
                if a == v:
                    a = p
                else:
                    b = p
            if witness is not None:
                break
            smaller_cases += 1
        if witness is not None:
            break
    assert witness is not None and witness["n"] == 5 and witness["swap"] == [2, 4]
    labels = [1, 2, 4, 8, 15]
    # Independent subtree definition, not the candidate's postorder loop.
    def descendant_of(v, ancestor):
        while v and v != ancestor:
            v = parent(v)
        return v == ancestor
    values = []
    for child in range(1, 5):
        value = 0
        for v, label in enumerate(labels):
            if descendant_of(v, child):
                value ^= label
        values.append(value)
    delta = labels[2] ^ labels[4]
    for child, _ in witness["partial_edge_sequence"]:
        values[child - 1] ^= delta
    decoded = [0] * 5
    for child, value in enumerate(values, 1):
        decoded[child] ^= value
        decoded[parent(child)] ^= value
    assert decoded == [10, 9, 15, 8, 4]
    assert [i for i, (a, b) in enumerate(zip(labels, decoded)) if a != b] == witness["boundary"]
    witness.update({"distinct_labels": labels, "fixed_sum": 0, "delta": delta,
                    "intermediate_decode": decoded, "cases_without_four_boundary_before_first": smaller_cases,
                    "scope": "Original two-ended tree_locator.rs, not ordered_tree_locator.rs."})
    return witness


def adaptive_check():
    reports = []
    inf = 10 ** 6
    for h in range(1, 4):
        columns = [g for g in range(1, 1 << h) if g.bit_count() <= 2]
        counts = {"unit": 0, "nonnegative_weighted": 0}
        impossible = {key: 0 for key in counts}
        for matrix in product(columns, repeat=3):
            hint_forms = [sum(((g >> i) & 1) << j for j, g in enumerate(matrix))
                          for i in range(h)]
            for target in range(3):
                other = [t for t in range(3) if t != target]
                for forbid_mask in range(4):
                    forbidden = [t for j, t in enumerate(other) if forbid_mask >> j & 1]
                    allowed = [t for t in other if t not in forbidden]
                    forms = hint_forms + [1 << t for t in allowed]
                    target_ones = sum(1 << x for x in range(8) if x >> target & 1)
                    cell_ones = [sum(1 << x for x in range(8) if (x & f).bit_count() & 1)
                                 for f in forms]
                    for variant in counts:
                        hint_cost = [1] * h if variant == "unit" else [i % 3 for i in range(h)]
                        raw_cost = {t: (1 if variant == "unit" else (t + 1) % 3) for t in allowed}
                        costs = hint_cost + [raw_cost[t] for t in allowed]
                        best_linear = inf
                        for q in range(1 << h):
                            if not ((q & matrix[target]).bit_count() & 1):
                                continue
                            if any((q & matrix[t]).bit_count() & 1 for t in forbidden):
                                continue
                            cost = sum(hint_cost[i] for i in range(h) if q >> i & 1)
                            cost += sum(raw_cost[t] for t in allowed
                                        if (q & matrix[t]).bit_count() & 1)
                            best_linear = min(best_linear, cost)

                        @lru_cache(None)
                        def exact_decision_tree(inputs, available):
                            ones = inputs & target_ones
                            if not ones or ones == inputs:
                                return 0
                            best = inf
                            for i in range(len(forms)):
                                if not (available >> i & 1):
                                    continue
                                one = inputs & cell_ones[i]
                                zero = inputs ^ one
                                # A noninformative query cannot help with nonnegative fixed costs.
                                if not one or not zero:
                                    continue
                                rest = available ^ (1 << i)
                                branches = max(exact_decision_tree(one, rest),
                                               exact_decision_tree(zero, rest))
                                best = min(best, min(inf, costs[i] + branches))
                            return best

                        adaptive = exact_decision_tree(255, (1 << len(forms)) - 1)
                        assert adaptive == best_linear
                        counts[variant] += 1
                        impossible[variant] += best_linear == inf
        reports.append({"hint_rows": h, "independent_raw_bits": 3,
                        "instances_by_cost_model": counts,
                        "infeasible_by_cost_model": impossible})
    return reports


def two_frontier_boundary():
    pairs = steps = max_boundary = 0
    for n in range(3, 129):
        for s, t in combinations(range(n), 2):
            a, b = s, t
            boundary = set()
            written = set()
            pairs += 1
            while a != b:
                v = max(a, b)
                p = 0 if v <= 3 else (v - 2) // 2
                assert v not in written
                written.add(v)
                boundary.symmetric_difference_update((v, p))
                if a == v:
                    a = p
                else:
                    b = p
                predicted = set()
                for vertex in (s, a, t, b):
                    predicted.symmetric_difference_update((vertex,))
                assert predicted == boundary and len(boundary) <= 4
                max_boundary = max(max_boundary, len(boundary))
                steps += 1
            assert boundary == {s, t}
    return {"n_min": 3, "n_max": 128, "all_endpoint_pairs": pairs,
            "intermediate_steps": steps, "maximum_boundary_support": max_boundary,
            "identity": "boundary(F) = e_s + e_a + e_t + e_b over characteristic two",
            "scope": "The original two-ended walk has a constant four-vertex residual without a stored full path; publication is not checked."}


def marked_example():
    old = [(1, 0), (0, 1), (1, 0), (0, 1)]
    target = [(1, 1), (1, 0), (0, 1), (1, 0)]
    marked = [(0, 1, 1), (1, -1, 0), (0, 0, 0), (0, 0, 0)]
    silent = [(0, 0, 0), (0, 0, 0), (-1, 1, 0), (1, -1, 0)]
    def kernel(vec):
        return (all(a + b - r == 0 for a, b, r in vec)
                and sum(a - r for a, _, r in vec) == 0
                and sum(b for _, b, _ in vec) == 0)
    difference = [(a - c, b - d, int(i == 0))
                  for i, ((a, b), (c, d)) in enumerate(zip(target, old))]
    assert kernel(marked) and kernel(silent)
    assert [tuple(a + b for a, b in zip(m, s)) for m, s in zip(marked, silent)] == difference
    for move in [marked, silent]:
        assert all(a * b >= 0 and abs(a) <= abs(b)
                   for row, full in zip(move, difference) for a, b in zip(row, full))
        # These examples have only -1,0,1 coordinates. Enumerate every proper
        # conformal subvector; there is no assumed basis computation.
        flat = [a for row in move for a in row]
        support = [i for i, value in enumerate(flat) if value]
        for mask in range(1, (1 << len(support)) - 1):
            candidate = [0] * len(flat)
            for i, pos in enumerate(support):
                if mask >> i & 1:
                    candidate[pos] = flat[pos]
            assert not kernel(list(zip(candidate[::3], candidate[1::3], candidate[2::3])))
    direct = [tuple(a + da for a, da in zip(row, move[:2]))
              for row, move in zip(old, marked)]
    assert all(a + b == 1 + int(i == 0) for i, (a, b) in enumerate(direct))
    assert all(0 <= value <= 1 for row in direct for value in row)
    assert sum(a for a, _ in direct) == 3 and sum(b for _, b in direct) == 2
    return {"old": old, "chosen_target_with_extra_rearrangement": target,
            "marked_graver_summand": marked, "silent_graver_summand": silent,
            "direct_post_state_from_marked_only": direct,
            "data_blocks_changed_by_marked": 2,
            "scope": "One exact positive example; no general basis or stabilization constant computed."}


def main():
    root = Path(__file__).resolve().parents[1]
    paths = ["encoding/PERMUTATION_TWO_PROBE.md", "encoding/EXCHANGE_TREES.md",
             "encoding/tree_locator.rs", "complexity/GRAPHIC_DECODER.md",
             "complexity/graphic_decoder.rs", "sources/MARKED_GRAVER_RECOURSE.md"]
    hashes = {path: hashlib.sha256((root / path).read_bytes()).hexdigest() for path in paths}
    print(json.dumps({"status": "passed", "source_sha256_at_check": hashes,
                      "two_probe_rigidity": rigidity(),
                      "two_ended_four_boundary_witness": current_tree_witness(),
                      "two_frontier_positive_control": two_frontier_boundary(),
                      "adaptive_vs_linear": adaptive_check(),
                      "marked_graver_example": marked_example(),
                      "scope": "Finite independent adversarial checks supplement analytic proofs; no benchmark."}, indent=2))


if __name__ == "__main__":
    main()
