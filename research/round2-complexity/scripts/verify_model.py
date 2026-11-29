#!/usr/bin/env python3
"""Independent, standard-library finite checks of MODEL.md.

This is an exact correctness checker, not a performance benchmark.  Every
negative search result below comes from a completed finite search.  Run with
Python 3.10+ from any directory; the two JSON files are written beside MODEL.md
under evidence/.  The default verifies every RIR basis vector for k <= 5.
"""

from __future__ import annotations

import argparse
from collections import Counter
from hashlib import sha256
from itertools import combinations, product
import json
from math import comb
from pathlib import Path
import platform
import sys


def check(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def universe(k: int) -> tuple[list[tuple[int, ...]], list[int]]:
    sets = list(combinations(range(2 * k), k))
    return sets, [sum(1 << a for a in s) for s in sets]


def distance(s: int, t: int) -> int:
    return (s & ~t).bit_count()


def rir_basis_checks(max_k: int) -> list[dict]:
    results = []
    for k in range(1, max_k + 1):
        sets, vertices = universe(k)
        n = len(vertices)
        for d in range(k):
            hints = [sum(1 << a for a in u)
                     for size in range(d + 1)
                     for u in combinations(range(2 * k), size)]
            hint_rows = {
                u: sum(1 << t for t, value in enumerate(vertices) if not u & value)
                for u in hints
            }
            expected_f = sum(comb(k, i) for i in range(d + 1))
            expected_h = sum(comb(2 * k, i) for i in range(d + 1))
            expected_q = expected_f + sum(
                comb(k, j) ** 2 for j in range(d + 1, k + 1)
                if comb(j - 1, d) % 2
            )
            check(len(hints) == expected_h, f"hint count k={k},d={d}")
            update_fanouts = [sum(not (u & t) for u in hints) for t in vertices]
            check(set(update_fanouts) == {expected_f}, "update fanout")
            coefficient_histogram = Counter()
            integer_digest = sha256()
            hint_masks, correction_masks = [], []
            query_read_counts = []
            for s_index, s in enumerate(vertices):
                chosen_hints = [u for u in hints if not (u & ~s)]
                check(len(chosen_hints) == expected_f, "query hint count")
                # Build integer coefficients from actual disjoint-set hints,
                # without using the collapsed binomial formula.
                first = [0] * n
                xor_first = 0
                for u in chosen_hints:
                    sign = -1 if u.bit_count() % 2 else 1
                    for t_index, t in enumerate(vertices):
                        if not (u & t):
                            first[t_index] += sign
                    xor_first ^= hint_rows[u]
                corrected = first.copy()
                xor_correction = 0
                layer_counts = Counter()
                for t_index, t in enumerate(vertices):
                    j = distance(s, t)
                    check(j == k - len(set(sets[s_index]) & set(sets[t_index])),
                          "bitmask/set Johnson distance disagreement")
                    layer_counts[j] += 1
                    coefficient_histogram[first[t_index]] += 1
                    if j > d:
                        multiplier = comb(j - 1, d)
                        corrected[t_index] += (-1 if (d + 1) % 2 else 1) * multiplier
                        if multiplier % 2:
                            xor_correction |= 1 << t_index
                    expected = int(t_index == s_index)
                    check(corrected[t_index] == expected,
                          f"integer basis failure k={k},d={d},S={s},T={t}")
                    check((first[t_index] & 1) == ((xor_first >> t_index) & 1),
                          "integer-to-GF2 reduction")
                    delta_coefficient = sum(comb(j, i) for i in range(min(d, j) + 1)) & 1
                    check(delta_coefficient == ((xor_first >> t_index) & 1),
                          "pending-delta hint correction")
                    raw_coefficient = (xor_correction >> t_index) & 1
                    check((raw_coefficient ^ delta_coefficient) == expected,
                          "stale hints plus current raw data plus delta correction")
                check(all(layer_counts[j] == comb(k, j) ** 2 for j in range(k + 1)),
                      "Johnson layer cardinalities")
                check(xor_first ^ xor_correction == 1 << s_index, "GF2 basis recovery")
                reads = len(chosen_hints) + xor_correction.bit_count()
                check(reads == expected_q and reads >= 2, "query probe formula/bound")
                integer_digest.update((",".join(map(str, first)) + "\n").encode())
                hint_masks.append(xor_first)
                correction_masks.append(xor_correction)
                query_read_counts.append(reads)
            results.append({
                "k": k, "d": d, "L": n, "H": len(hints), "F": expected_f,
                "Q": expected_q, "basis_coefficients_checked": n * n,
                "integer_identity_passed": True, "gf2_identity_passed": True,
                "lazy_delta_identity_passed": True,
                "uncorrected_integer_coefficient_histogram": sorted(coefficient_histogram.items()),
                "uncorrected_integer_rows_sha256": integer_digest.hexdigest(),
                "gf2_hint_response_masks": hint_masks,
                "gf2_raw_correction_masks": correction_masks,
                "query_read_counts": query_read_counts,
                "update_fanouts": update_fanouts,
            })
    return results


def span_contains(rows: list[int], target: int) -> bool:
    """Gaussian elimination over GF(2), including dependent and zero rows."""
    pivots = {}
    for row in rows:
        while row:
            pivot = row.bit_length() - 1
            if pivot in pivots:
                row ^= pivots[pivot]
            else:
                pivots[pivot] = row
                break
    while target:
        pivot = target.bit_length() - 1
        if pivot not in pivots:
            return False
        target ^= pivots[pivot]
    return True


def truth_table_recoverable(rows: list[int], allowed: int, s: int, n: int) -> bool:
    """Test all observation fibers; allows arbitrary, nonlinear decoders."""
    observed = {}
    for x in range(1 << n):
        hints = sum(((x & row).bit_count() & 1) << h for h, row in enumerate(rows))
        signature = (hints, x & allowed)
        requested = (x >> s) & 1
        if signature in observed and observed[signature] != requested:
            return False
        observed[signature] = requested
    return True


def one_hint_matrix_checks() -> dict:
    _, vertices = universe(2)
    n = len(vertices)
    full = (1 << n) - 1
    allowed_by_d = {
        d: [sum(1 << t for t in range(n) if distance(vertices[s], vertices[t]) > d)
            for s in range(n)]
        for d in (0, 1)
    }
    records = []
    rank_query_count = 0
    truth_table_query_count = 0
    for h in range(n + 1):
        stats = {d: {"valid": 0, "recoverable_query_count_histogram": Counter(),
                     "first_valid_rows": None} for d in (0, 1)}
        matrix_count = 0
        # A column chooses zero or exactly one of H rows.  This is all
        # column-weight-at-most-one matrices with labelled rows, not sampling.
        for assignment in product(range(h + 1), repeat=n):
            matrix_count += 1
            rows = [0] * h
            for column, row in enumerate(assignment):
                if row:
                    rows[row - 1] |= 1 << column
            for d in (0, 1):
                recovered = []
                for s, allowed in enumerate(allowed_by_d[d]):
                    forbidden = full ^ allowed
                    answer = span_contains([row & forbidden for row in rows], 1 << s)
                    rank_query_count += 1
                    recovered.append(answer)
                    if h <= 2:
                        independent = truth_table_recoverable(rows, allowed, s, n)
                        truth_table_query_count += 1
                        check(answer == independent, "rank versus nonlinear observation fibers")
                grouping = all(assignment) and all(
                    assignment[s] != assignment[t] or distance(vertices[s], vertices[t]) > d
                    for s in range(n) for t in range(s + 1, n)
                )
                check(all(recovered) == grouping,
                      f"one-hint lemma mismatch H={h},d={d},assignment={assignment}")
                stats[d]["recoverable_query_count_histogram"][sum(recovered)] += 1
                if all(recovered):
                    stats[d]["valid"] += 1
                    if stats[d]["first_valid_rows"] is None:
                        stats[d]["first_valid_rows"] = rows.copy()
        check(matrix_count == (h + 1) ** n, "matrix enumeration cardinality")
        for d in (0, 1):
            records.append({
                "k": 2, "d": d, "H": h, "matrices_checked": matrix_count,
                "valid_matrices": stats[d]["valid"],
                "recoverable_query_count_histogram": sorted(
                    stats[d]["recoverable_query_count_histogram"].items()),
                "first_valid_rows": stats[d]["first_valid_rows"],
                "nonlinear_truth_table_crosscheck_performed": h <= 2,
            })
    # Invertibly mixing three complement-pair parities preserves recovery,
    # while destroying the column-weight-one property.  The lemma must not be
    # promoted to a characterization of unrestricted linear hint matrices.
    dense_rows = [0b110011, 0b011110, 0b001100]
    check(all(span_contains([row & (full ^ allowed_by_d[1][s]) for row in dense_rows],
                            1 << s) for s in range(n)), "mixed parity recovery")
    weights = [sum((row >> s) & 1 for row in dense_rows) for s in range(n)]
    check(max(weights) > 1, "mixed parity example must be outside the hypothesis")
    return {
        "status": "passed", "records": records,
        "distinct_labelled_matrices_checked": sum((h + 1) ** n for h in range(n + 1)),
        "rank_query_checks": rank_query_count,
        "nonlinear_observation_fiber_checks": truth_table_query_count,
        "scope": "All k=2, d=0/1 matrices of column weight <=1, H=0..6; empty rows allowed.",
        "outside_model_recoverable_example": {
            "k": 2, "d": 1, "rows": dense_rows, "column_weights": weights,
            "all_queries_recoverable": True,
        },
    }


def enumerate_legal_groups(vertices: list[int], d: int) -> tuple[list[int], dict]:
    n = len(vertices)
    compatibility = [sum(1 << t for t in range(n)
                         if t != s and distance(vertices[s], vertices[t]) > d)
                     for s in range(n)]
    groups = []
    calls = 0

    def extend(chosen: int, candidates: int) -> None:
        nonlocal calls
        calls += 1
        while candidates:
            bit = candidates & -candidates
            v = bit.bit_length() - 1
            candidates ^= bit
            group = chosen | bit
            groups.append(group)
            extend(group, candidates & compatibility[v])

    extend(0, (1 << n) - 1)
    check(len(set(groups)) == len(groups), "duplicate legal groups")
    raw = {"recursive_calls": calls, "nonempty_groups": len(groups),
           "group_size_histogram": sorted(Counter(g.bit_count() for g in groups).items())}
    if n == 20 and d == 1:
        # A second complete enumeration: scan all 2^20-1 nonempty masks using
        # a bottom-up subset recurrence, independent of the clique recursion.
        legal = bytearray(1 << n)
        legal[0] = 1
        direct = []
        for mask in range(1, 1 << n):
            bit = mask & -mask
            v = bit.bit_length() - 1
            tail = mask ^ bit
            if legal[tail] and not (tail & ~compatibility[v]):
                legal[mask] = 1
                direct.append(mask)
        check(set(direct) == set(groups), "independent complete group enumeration")
        raw["all_subset_crosscheck"] = {"subsets_checked": (1 << n) - 1,
                                        "legal_nonempty_subsets": len(direct), "passed": True}
    return groups, raw


def verify_partition(groups: list[int], vertices: list[int], d: int) -> None:
    covered = 0
    for group in groups:
        check(group != 0 and not (group & covered), "partition empty/overlapping group")
        indices = [i for i in range(len(vertices)) if group >> i & 1]
        check(all(distance(vertices[i], vertices[j]) > d for i, j in combinations(indices, 2)),
              "partition contains forbidden pair")
        covered |= group
    check(covered == (1 << len(vertices)) - 1, "partition does not cover universe")


def partition_search(groups: list[int], n: int, alpha: int, target: int) -> dict:
    by_vertex = [sorted((g for g in groups if g >> v & 1), key=lambda g: (-g.bit_count(), g))
                 for v in range(n)]
    failed = set()
    trace = []
    counters = Counter()

    def search(remaining: int, left: int, parent: int) -> list[int] | None:
        call_id = len(trace)
        # Each row is [parent_call_id, remaining_mask, remaining_budget, outcome].
        trace.append([parent, remaining, left, "pending"])
        counters["calls"] += 1
        if not remaining:
            trace[call_id][3] = "empty_success"
            counters["empty_success"] += 1
            return []
        if left == 0 or remaining.bit_count() > left * alpha:
            trace[call_id][3] = "capacity_failure"
            counters["capacity_prunes"] += 1
            return None
        state = (remaining, left)
        if state in failed:
            trace[call_id][3] = "memo_failure"
            counters["memo_hits"] += 1
            return None
        counters["expanded_states"] += 1
        anchor = (remaining & -remaining).bit_length() - 1
        for group in by_vertex[anchor]:
            counters["candidate_groups_considered"] += 1
            if group & remaining == group:
                counters["branches"] += 1
                suffix = search(remaining ^ group, left - 1, call_id)
                if suffix is not None:
                    trace[call_id][3] = "witness_success"
                    return [group] + suffix
        failed.add(state)
        counters["exhausted_states"] += 1
        trace[call_id][3] = "exhausted_failure"
        return None

    witness = search((1 << n) - 1, target, -1)
    check(all(row[3] != "pending" for row in trace), "incomplete search trace")
    counters["unique_states"] = len({(row[1], row[2]) for row in trace})
    counters["failed_memo_states"] = len(failed)
    certificate_edges = 0
    if witness is None:
        # Verify the complete negative certificate separately.  Every legal
        # choice at a failed state leads to either a capacity contradiction or
        # another listed failed state with a strictly smaller budget.
        check(((1 << n) - 1, target) in failed, "missing failed root certificate")
        for remaining, left in failed:
            anchor = (remaining & -remaining).bit_length() - 1
            for group in by_vertex[anchor]:
                if group & remaining == group:
                    child = remaining ^ group
                    capacity = child != 0 and (left == 1 or child.bit_count() > (left - 1) * alpha)
                    check(capacity or (child, left - 1) in failed,
                          "incomplete or invalid negative-search certificate")
                    certificate_edges += 1
    return {
        "target_groups": target, "completed": True, "feasible": witness is not None,
        "counters": dict(sorted(counters.items())),
        "trace_schema": ["parent_call_id", "remaining_vertex_mask", "groups_left", "outcome"],
        "trace": trace, "failed_state_certificate": sorted([list(s) for s in failed]),
        "negative_certificate_edges_checked": certificate_edges,
        "witness_group_masks": witness,
    }


def exact_partitions() -> list[dict]:
    results = []
    for k, d in [(2, 0), (2, 1), (3, 0), (3, 1), (3, 2)]:
        sets, vertices = universe(k)
        n = len(vertices)
        t = k - d
        packing = comb(2 * k, t) // comb(k, t)
        if d == 0:
            # Every pair of distinct k-subsets has positive Johnson distance.
            # One complete group is optimal; no 2^20 enumeration is needed.
            alpha = n
            witness = [(1 << n) - 1]
            groups = None
            enumeration = {"method": "all distinct vertices are compatible", "recursive_calls": 0,
                           "nonempty_groups_by_formula": (1 << n) - 1}
            searches = []
        else:
            groups, enumeration = enumerate_legal_groups(vertices, d)
            alpha = max(group.bit_count() for group in groups)
            searches = []
            target = (n + alpha - 1) // alpha
            while True:
                result = partition_search(groups, n, alpha, target)
                searches.append(result)
                if result["feasible"]:
                    witness = result["witness_group_masks"]
                    break
                target += 1
        check(alpha <= packing, "packing bound contradicted")
        verify_partition(witness, vertices, d)
        packing_groups = groups if groups is not None else witness
        packing_incidences = 0
        for group in packing_groups:
            used_subsets = set()
            for vertex in range(n):
                if group >> vertex & 1:
                    for subset in combinations(sets[vertex], t):
                        check(subset not in used_subsets, "packing subset reused in one legal group")
                        used_subsets.add(subset)
                        packing_incidences += 1
            check(len(used_subsets) == group.bit_count() * comb(k, t)
                  and len(used_subsets) <= comb(2 * k, t), "packing incidence count")
        result = {
            "k": k, "d": d, "L": n, "t": t, "packing_upper_bound_on_A": packing,
            "exact_A": alpha, "ceil_L_over_exact_A": (n + alpha - 1) // alpha,
            "optimal_groups": len(witness), "status": "proven_finite_optimum",
            "vertices_lexicographic": sets, "vertex_set_masks": vertices,
            "group_enumeration": enumeration,
            "packing_certificate_groups_checked": len(packing_groups),
            "packing_subset_incidences_checked": packing_incidences,
            "all_legal_nonempty_group_masks": sorted(groups) if groups is not None else None,
            "searches": searches,
            "witness_group_masks": witness,
            "witness_vertex_indices": [[i for i in range(n) if g >> i & 1] for g in witness],
            "witness_sets": [[sets[i] for i in range(n) if g >> i & 1] for g in witness],
            "witness_checked": True,
        }
        if (k, d) == (3, 1):
            maximum_groups = [g for g in groups if g.bit_count() == alpha]
            checked = 0
            exact_covers = 0
            # If five groups cover twenty vertices and A=4, every group must
            # have four vertices.  Check all C(30,5)=142506 selections too.
            for selected in combinations(maximum_groups, 5):
                checked += 1
                union = 0
                for group in selected:
                    union |= group
                if union == (1 << n) - 1:
                    exact_covers += 1
            check(checked == comb(len(maximum_groups), 5) and exact_covers == 0,
                  "independent five-group cover enumeration")
            result["independent_five_group_obstruction"] = {
                "maximum_groups": len(maximum_groups), "combinations_checked": checked,
                "exact_covers": exact_covers, "complete": True,
            }
        results.append(result)
    return results


def explicit_counterexamples() -> dict:
    sets, vertices = universe(2)
    s = sets.index((0, 1))
    t = sets.index((0, 2))
    hints_read = [0, 1 << 0, 1 << 1]
    affected_read_hints = [u for u in hints_read if not u & vertices[t]]
    mixed_values = {0: 1, 1 << 0: 0, 1 << 1: 0}
    mixed_result = 0
    for u in hints_read:
        mixed_result ^= mixed_values[u]
    check(affected_read_hints == [0, 1 << 1] and mixed_result == 1 and s != t,
          "mixed-publication counterexample")
    far_t = sets.index((2, 3))
    j = distance(vertices[s], vertices[far_t])
    raw_result = comb(j - 1, 1) & 1
    correction = sum(comb(j, i) for i in range(2)) & 1
    check(raw_result == 1 and correction == 1 and raw_result ^ correction == 0,
          "missing pending-delta correction counterexample")
    return {
        "mixed_publication": {
            "k": 2, "d": 1, "query_set": [0, 1], "updated_set": [0, 2],
            "initial_data": [0] * 6, "update_delta": 1,
            "observed_hint_set_masks_and_values": [[u, mixed_values[u]] for u in hints_read],
            "decoder_result": mixed_result, "actual_query_value_before_and_after": 0,
            "SC_interleaving": "publish h_empty; read all query hints and complement; publish h_{1}",
        },
        "uncorrected_stale_hints": {
            "k": 2, "d": 1, "query_set": [0, 1], "updated_set": [2, 3],
            "initial_data": [0] * 6, "update_delta": 1,
            "stale_hints_current_raw_result": raw_result, "delta_correction": correction,
            "corrected_result": raw_result ^ correction, "actual_query_value": 0,
        },
    }


def write_json(path: Path, value: dict) -> None:
    path.write_text(json.dumps(value, ensure_ascii=False, separators=(",", ":")) + "\n")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--max-k", type=int, default=5)
    args = parser.parse_args()
    check(args.max_k >= 1, "--max-k must be positive")
    root = Path(__file__).resolve().parent.parent
    evidence = root / "evidence"
    evidence.mkdir(exist_ok=True)
    provenance = {
        "checker_sha256": sha256(Path(__file__).read_bytes()).hexdigest(),
        "model_sha256": sha256((root / "MODEL.md").read_bytes()).hexdigest(),
        "python": platform.python_version(), "python_implementation": platform.python_implementation(),
        "standard_library_only": True, "performance_experiment": False,
    }
    partitions = exact_partitions()
    write_json(evidence / "partitions.json", {
        "schema_version": 1, "status": "passed", "provenance": provenance, "cases": partitions,
        "negative_results_policy": "Only completed exhaustive searches, never timeouts.",
    })
    print("Partition optima:", [(r["k"], r["d"], r["optimal_groups"]) for r in partitions], flush=True)
    rir = rir_basis_checks(args.max_k)
    print("RIR integer/GF2/delta basis coefficients checked:", sum(r["basis_coefficients_checked"] for r in rir), flush=True)
    matrices = one_hint_matrix_checks()
    counterexamples = explicit_counterexamples()
    write_json(evidence / "model-checks.json", {
        "schema_version": 1, "status": "passed", "provenance": provenance,
        "max_k": args.max_k, "rir_cases": rir,
        "basis_coefficients_checked_per_identity": sum(r["basis_coefficients_checked"] for r in rir),
        "one_hint_matrices": matrices, "counterexamples": counterexamples,
        "limitations": ["Finite verification does not replace the general proof.",
                        "No concurrent implementation, Rust unsafe code, CPU or PMU test is checked.",
                        "No formal proof assistant replay is performed by this script."],
    })
    print("One-hint matrices checked:", matrices["distinct_labelled_matrices_checked"], flush=True)
    print("All exact finite checks passed.", flush=True)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as error:
        print(f"CHECK FAILED: {error}", file=sys.stderr)
        raise SystemExit(1)
