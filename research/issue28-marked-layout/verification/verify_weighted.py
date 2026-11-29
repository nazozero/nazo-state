#!/usr/bin/env python3
"""Finite exact-identity tests of weighted conformal extraction and its limits.

This shares only the independent exact target enumerator with the primary
oracle. No Rust implementation, solver, or external dependency is imported.
Proper conformal subvectors enumerate integer amplitudes, not just supports.
"""
from __future__ import annotations

import argparse
from collections import Counter
from functools import lru_cache
from hashlib import sha256
from itertools import permutations, product
import json
from pathlib import Path

from verify_exact_layout import Token, exact_targets, old_tokens, token


@lru_cache(maxsize=None)
def primitive(delta: tuple[int, ...], q: int, n: int,
              local_request: int, global_request: tuple[int, ...]) -> bool:
    stride = q+2  # typed counts, one total-capacity slack, one request marker

    def kernel(vector):
        markers = sum(vector[i*stride+q+1] for i in range(n))
        return (all(sum(vector[i*stride:i*stride+q+1]) ==
                    local_request*vector[i*stride+q+1] for i in range(n))
                and all(sum(vector[i*stride+t] for i in range(n)) ==
                        global_request[t]*markers for t in range(q)))

    assert kernel(delta)
    support = [i for i, value in enumerate(delta) if value]
    full = tuple(delta[i] for i in support)
    intervals = [range(0, value+1) if value > 0 else range(0, value-1, -1)
                 for value in full]
    for choice in product(*intervals):
        if not any(choice) or choice == full:
            continue
        candidate = [0] * len(delta)
        for i, value in zip(support, choice):
            candidate[i] = value
        if kernel(candidate):
            return False
    return True


def masks_of(tokens, homes, n):
    masks = [0]*n
    for item, home in zip(tokens, homes):
        assert not masks[home] & (1 << item.kind)
        masks[home] |= 1 << item.kind
    return tuple(masks)


def marked_delta(old_masks, new_masks, old_capacities, new_capacities, q, anchor):
    delta = []
    for i, (old, new) in enumerate(zip(old_masks, new_masks)):
        delta.extend(int(bool(new & (1 << t)))-int(bool(old & (1 << t))) for t in range(q))
        delta.append(new_capacities[i]-new.bit_count()-old_capacities[i]+old.bit_count())
        delta.append(int(i == anchor))
    return tuple(delta)


def profiles(tokens):
    return [
        {item.number: 1 for item in tokens},
        {item.number: 0 if item.number % 3 == 0 else 1+item.number % 5 for item in tokens},
        {item.number: 13-item.number % 11 for item in tokens},
    ]


def native_cost(tokens, homes, weights):
    return sum(weights[item.number] for item, home in zip(tokens, homes)
               if item.old_home is not None and item.old_home != home)


def typed_weighted_cases():
    reports = []
    for q, n in [(2, n) for n in range(1, 4)] + [(3, n) for n in range(1, 3)]:
        stats = Counter()
        for old_masks in product(range(1 << q), repeat=n):
            old = old_tokens(old_masks, q)
            unchanged = exact_targets(old, q, n)
            inserted = []
            for kind in range(q):
                tokens = old + (token(n*q, kind, None),)
                inserted.append((tokens, exact_targets(tokens, q, n)))
            deleted = []
            for index, named in enumerate(old):
                survivors = old[:index]+old[index+1:]
                deleted.append((named, survivors, exact_targets(survivors, q, n)))
            for capacities in product(*(range(mask.bit_count(), q+1) for mask in old_masks)):
                requests = []
                for kind, (tokens, targets) in enumerate(inserted):
                    d = tuple(int(t == kind) for t in range(q))
                    requests.append(("insert", 0, 0, d, tokens, targets))
                for named, tokens, targets in deleted:
                    d = tuple(-int(t == named.kind) for t in range(q))
                    requests.append(("named_delete", named.old_home, 0, d, tokens, targets))
                for anchor, capacity in enumerate(capacities):
                    if capacity > 0:
                        requests.append(("shrink", anchor, -1, (0,)*q, old, unchanged))
                    if capacity < q:
                        requests.append(("capacity_grow", anchor, 1, (0,)*q, old, unchanged))
                        for kind, (tokens, targets) in enumerate(inserted):
                            d = tuple(int(t == kind) for t in range(q))
                            requests.append(("grow_insert", anchor, 1, d, tokens, targets))
                for operation, anchor, local_request, d, tokens, targets in requests:
                    new_capacities = list(capacities)
                    new_capacities[anchor] += local_request
                    feasible = []
                    for target in targets:
                        if all(count <= cap for count, cap in zip(target.counts, new_capacities)):
                            new_masks = masks_of(tokens, target.homes, n)
                            delta = marked_delta(old_masks, new_masks, capacities,
                                                 new_capacities, q, anchor)
                            p = primitive(delta, q, n, local_request, d)
                            feasible.append((target, new_masks, p))
                    stats[operation+"_requests"] += 1
                    if not feasible:
                        stats["infeasible_requests"] += 1
                        continue
                    stats["admitted_requests"] += 1
                    stats["exact_target_assignments_checked"] += len(feasible)
                    for weights in profiles(tokens):
                        best = min(native_cost(tokens, t.homes, weights) for t, _, _ in feasible)
                        primitive_best = min(native_cost(tokens, t.homes, weights)
                                             for t, _, p in feasible if p)
                        assert best == primitive_best, (operation, q, old_masks, capacities,
                                                        anchor, d, weights, best, primitive_best)
                        # A separate exact-endpoint comparison checks the
                        # decorated lift formula, not only global optimality.
                        endpoint_costs = {}
                        for target, new_masks, _ in feasible:
                            cost = native_cost(tokens, target.homes, weights)
                            endpoint_costs[new_masks] = min(cost, endpoint_costs.get(new_masks, cost))
                        for new_masks, cost in endpoint_costs.items():
                            predicted = sum(weights[item.number] for item in tokens
                                if item.old_home is not None
                                and not new_masks[item.old_home] & (1 << item.kind))
                            assert cost == predicted
                        stats["weighted_optimum_comparisons"] += 1
                        stats["weighted_endpoint_formula_checks"] += len(endpoint_costs)
        reports.append({"q": q, "n": n, **stats})
    return reports


def multiple_same_class_donors():
    """Check k-cheapest selection with up to two distinct donors per cell."""
    checked = 0
    for n in (2, 3):
        for counts in product(range(3), repeat=n):
            homes = tuple(i for i, count in enumerate(counts) for _ in range(count))
            for fresh in (0, 1):
                total = len(homes)+fresh
                if total > 2*n:
                    continue
                weights = tuple(1+(i*7)%11 for i in range(len(homes)))
                minima = {}
                for destinations in product(range(n), repeat=total):
                    target = tuple(destinations.count(i) for i in range(n))
                    if max(target, default=0) > 2:
                        continue
                    cost = sum(weights[k] for k, home in enumerate(homes)
                               if destinations[k] != home)
                    minima[target] = min(cost, minima.get(target, cost))
                for target, cost in minima.items():
                    predicted = 0
                    for i, count in enumerate(counts):
                        outgoing = max(count-target[i], 0)
                        donor_weights = sorted(weights[k] for k, home in enumerate(homes) if home == i)
                        predicted += sum(donor_weights[:outgoing])
                    assert cost == predicted
                    checked += 1
    return {"blocks": [2, 3], "same_class_capacity_per_block": 2,
            "fresh_insert_counts": [0, 1], "exact_weighted_endpoint_checks": checked}


def retag_countercontrol():
    q, n = 2, 3
    old_masks, capacities = (1, 1, 2), (1, 1, 1)
    old = old_tokens(old_masks, q)
    named = old[0]
    retagged = Token(named.number, 1, named.key, named.payload, named.old_home)
    tokens = (retagged,) + old[1:]
    weights = {named.number: 100, old[1].number: 1, old[2].number: 1}
    costs = {}
    for target in exact_targets(tokens, q, n):
        if target.counts != capacities:
            continue
        mask = masks_of(tokens, target.homes, n)
        cost = native_cost(tokens, target.homes, weights)
        costs[mask] = min(cost, costs.get(mask, cost))
    full, reduced = (2, 2, 1), (1, 2, 2)
    z = marked_delta(old_masks, full, capacities, capacities, q, 0)
    h = marked_delta(old_masks, reduced, capacities, capacities, q, 0)
    assert all(a*b >= 0 and abs(a) <= abs(b) for a, b in zip(h, z))
    assert primitive(h, q, n, 0, (-1, 1))
    assert costs[full] == 2 and costs[reduced] == 101
    return {"old_masks": old_masks, "named_token": named.number,
            "new_kind": 1, "weights": weights, "full_target_masks": full,
            "conformal_primitive_target_masks": reduced,
            "full_target_exact_cost": costs[full], "conformal_primitive_exact_cost": costs[reduced],
            "global_optimum": min(costs.values()),
            "scope": "refutes monotone extraction for retag; does not refute existence of some optimal primitive"}


def destination_cost_counterfamily():
    reports = []
    for n in range(1, 9):
        old_masks = (1,)*n+(0,)
        old_capacities = (1,)*(n+1)
        new_masks = (0,)+(1,)*n
        new_capacities = (0,)+(1,)*n
        delta = marked_delta(old_masks, new_masks, old_capacities, new_capacities, 1, 0)
        assert primitive(delta, 1, n+1, -1, (0,))
        best = None
        winners = []
        for destinations in permutations(range(1, n+1)):
            cost = sum(0 if destination == i else 1 if destination == i+1 else n+1
                       for i, destination in enumerate(destinations))
            if best is None or cost < best:
                best, winners = cost, [destinations]
            elif cost == best:
                winners.append(destinations)
        assert best == n and winners == [tuple(range(1, n+1))]
        reports.append({"old_tokens": n, "count_marked_primitive_support": 2,
                        "unique_optimal_exact_cost": best,
                        "optimal_existing_tokens_moved": n,
                        "optimal_changed_token_blocks": n+1,
                        "direct_one_token_cost": 1 if n == 1 else n+1})
    return reports


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    reports = typed_weighted_cases()
    receipt = {"status": "passed", "typed_weighted_reports": reports,
        "multiple_same_class_donors": multiple_same_class_donors(),
        "retag_monotonicity_countercontrol": retag_countercontrol(),
        "destination_cost_unbounded_optimal_movement": destination_cost_counterfamily(),
        "primitive_vectors_checked": primitive.cache_info().misses,
        "weighted_optimum_comparisons": sum(row["weighted_optimum_comparisons"] for row in reports),
        "source_sha256": sha256(Path(__file__).read_bytes()).hexdigest(),
        "shared_exact_oracle_sha256": sha256(Path(__file__).with_name("verify_exact_layout.py").read_bytes()).hexdigest(),
        "scope": "finite exact endpoint and conformal certificate checks, not weighted Rust implementation or timing"}
    args.out.write_text(json.dumps(receipt, indent=2)+"\n")
    print(json.dumps({"status": receipt["status"],
        "weighted_optimum_comparisons": receipt["weighted_optimum_comparisons"],
        "primitive_vectors_checked": receipt["primitive_vectors_checked"]}))


if __name__ == "__main__":
    main()
